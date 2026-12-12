//! Run screen files (Goal 10 step 10.2, D107): the demo's loads and
//! writes back the same; each refusal of the file; each mark of an
//! object; unknown keys.

#![allow(clippy::unwrap_used)] // test helpers

use vc_config::{
    AskedPlace, ButtonDef, Catalogue, DEMO_BUS, DEMO_DEVICES, DEMO_RUN_SCREEN, ObjectKind,
    ObjectType, RunContext, RunObject, RunScreen, check_run_screen, parse_run_screen, resolve,
    resolve_devices,
};

/// The demo tool as the run screen sees it: its behaviors and recipes
/// listed, its readings from its device file and each kind's table in
/// `vc-api` (step 10.3).
struct Demo;

impl RunContext for Demo {
    fn behavior(&self, behavior: &str) -> Option<bool> {
        match behavior {
            "tool.prepare" | "tool.shut_down" | "loadlock.pump_down" | "loadlock.vent"
            | "chamber.pump_down" | "chamber.vent" => Some(false),
            "tool.run_recipe" | "chamber.process" => Some(true),
            _ => None,
        }
    }

    fn recipe_problem(&self, behavior: &str, recipe: &str) -> Option<String> {
        match (behavior, recipe) {
            ("tool.run_recipe" | "chamber.process", "descum" | "oxide_etch") => None,
            (_, "broken") => Some("step 1 (Etch): time is missing".into()),
            (_, "descum" | "oxide_etch") => Some(format!("`{recipe}` is for chamber.process")),
            _ => Some(format!("there is no recipe `{recipe}`")),
        }
    }

    fn has_reading(&self, reading: &str) -> bool {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        devices.devices.iter().any(|d| {
            d.kind()
                .readings()
                .iter()
                .any(|r| format!("{}.{}", d.full_name(), r.name()) == reading)
        })
    }

    fn has_owner(&self, owner: &str) -> bool {
        ["tool", "chamber", "loadlock"].contains(&owner)
    }
}

/// A screen of one object, as text.
fn one(object: &str) -> String {
    format!(r#"{{ "grid": [20, 10], "objects": [ {object} ] }}"#)
}

/// The problem a file is refused with.
fn refused(text: &str) -> String {
    parse_run_screen(text).unwrap_err().to_string()
}

/// The marks of a screen of one object.
fn marks(object: &str) -> Vec<(String, bool)> {
    let screen = parse_run_screen(&one(object)).unwrap();
    check_run_screen(&screen, &Demo)
        .into_iter()
        .map(|p| (p.text, p.refuses_save))
        .collect()
}

#[test]
fn the_demo_screen_loads_with_no_marks() {
    let screen = parse_run_screen(DEMO_RUN_SCREEN).unwrap();
    assert_eq!(screen.grid, [48, 27]);
    let types: Vec<ObjectType> = screen
        .objects
        .iter()
        .map(|o| o.kind.object_type())
        .collect();
    for t in ObjectType::ALL {
        assert!(types.contains(&t), "the demo has a {}", t.key());
    }
    assert_eq!(check_run_screen(&screen, &Demo), vec![]);
    let clean = &screen.objects[3];
    assert_eq!(
        clean.kind,
        ObjectKind::RecipeButton {
            button: ButtonDef {
                behavior: "tool.run_recipe".into(),
                text: Some("Clean".into()),
                confirm: false,
                confirm_abort: false,
                confirm_retry: false,
            },
            recipe: "descum".into(),
            asked: AskedPlace::Prompt,
        }
    );
    assert_eq!(screen.objects[4].kind.asked(), Some(AskedPlace::Table));
}

#[test]
fn a_screen_is_written_as_it_was_read() {
    let screen = parse_run_screen(DEMO_RUN_SCREEN).unwrap();
    let again = parse_run_screen(&screen.to_json()).unwrap();
    assert_eq!(again, screen);
    // Defaults are not written.
    let text = screen.to_json();
    assert!(!text.contains("\"prompt\""), "{text}");
    assert!(!text.contains("confirm"), "{text}");
    let mut confirmed = screen.clone();
    if let ObjectKind::Button(b) = &mut confirmed.objects[0].kind {
        b.confirm = true;
    }
    assert_eq!(parse_run_screen(&confirmed.to_json()).unwrap(), confirmed);
    // Each of Start, Abort, and Retry asks first on its own flag
    // (Goal 11, step 11.10).
    if let ObjectKind::Button(b) = &mut confirmed.objects[1].kind {
        b.confirm_abort = true;
    }
    if let ObjectKind::Button(b) = &mut confirmed.objects[2].kind {
        b.confirm_retry = true;
    }
    let text = confirmed.to_json();
    assert!(text.contains("\"confirm_abort\": true"), "{text}");
    assert!(text.contains("\"confirm_retry\": true"), "{text}");
    assert_eq!(parse_run_screen(&text).unwrap(), confirmed);
    assert_eq!(
        refused(&one(
            r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "tool.prepare", "confirm_retry": "yes" }"#
        )),
        "object 1 (button): `confirm_retry` must be true or false"
    );
    assert_eq!(
        parse_run_screen(&RunScreen::default().to_json()).unwrap(),
        RunScreen::default()
    );
}

#[test]
fn unknown_keys_are_refused() {
    assert_eq!(
        refused(r#"{ "grid": [4, 4], "pages": [] }"#),
        "`pages`: unknown key"
    );
    assert_eq!(
        refused(&one(
            r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "tool.prepare", "recipe": "descum" }"#
        )),
        "object 1 (button): `recipe`: unknown key for a button"
    );
    assert_eq!(
        refused(&one(
            r#"{ "type": "status", "at": [0, 0], "size": [8, 1], "owner": "tool", "asked": "table" }"#
        )),
        "object 1 (status): `asked`: unknown key for a status line"
    );
    assert_eq!(
        refused(&one(
            r#"{ "type": "variables", "at": [0, 0], "size": [9, 2], "rows": [ { "name": "P", "readback": "chamber.g_chamber.pressure", "unit": "Torr" } ] }"#
        )),
        "object 1 (variables): row 1: `unit`: unknown key"
    );
}

#[test]
fn wrong_shapes_are_refused() {
    let cases = [
        ("[]", "must be an object, `{ … }`"),
        (
            r#"{ "objects": [] }"#,
            "`grid` is missing; give `[columns, rows]`",
        ),
        (r#"{ "grid": [4] }"#, "`grid` must be `[columns, rows]`"),
        (r#"{ "grid": [0, 4] }"#, "`grid` must be at least 1 × 1"),
        (
            &one(r#"{ "type": "lamp", "at": [0, 0], "size": [1, 1] }"#),
            "object 1: `type` \"lamp\" is not one of button, recipe_button, recipe_select, variables, status",
        ),
        (
            &one(r#"{ "type": "button", "size": [3, 2], "behavior": "tool.prepare" }"#),
            "object 1 (button): `at` is missing",
        ),
        (
            &one(
                r#"{ "type": "button", "at": [0, -1], "size": [3, 2], "behavior": "tool.prepare" }"#,
            ),
            "object 1 (button): `at` must be `[column, row]`",
        ),
        (
            &one(r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "prepare" }"#),
            "object 1 (button): `behavior` \"prepare\" must be `owner.behavior`, such as \"tool.prepare\"",
        ),
        (
            &one(
                r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "tool.prepare", "text": " " }"#,
            ),
            "object 1 (button): `text` is empty",
        ),
        (
            &one(
                r#"{ "type": "recipe_button", "at": [0, 0], "size": [3, 2], "behavior": "tool.run_recipe" }"#,
            ),
            "object 1 (recipe_button): `recipe` is missing; name the recipe it starts",
        ),
        (
            &one(
                r#"{ "type": "recipe_select", "at": [0, 0], "size": [8, 1], "behavior": "tool.run_recipe", "asked": "later" }"#,
            ),
            "object 1 (recipe_select): `asked` must be \"prompt\" or \"table\"",
        ),
        (
            &one(r#"{ "type": "variables", "at": [0, 0], "size": [9, 1], "rows": [] }"#),
            "object 1 (variables): `rows` is empty; a table has a row",
        ),
        (
            &one(
                r#"{ "type": "variables", "at": [0, 0], "size": [9, 2], "rows": [ { "name": "P" } ] }"#,
            ),
            "object 1 (variables): row 1: give a `setpoint`, a `readback`, or both",
        ),
        (
            &one(
                r#"{ "type": "variables", "at": [0, 0], "size": [9, 2], "rows": [ { "name": "P", "readback": "g_chamber.pressure" } ] }"#,
            ),
            "object 1 (variables): row 1: `readback` \"g_chamber.pressure\" must be `system.device.reading`",
        ),
        (
            &one(r#"{ "type": "status", "at": [0, 0], "size": [8, 1] }"#),
            "object 1 (status): `owner` is missing; give \"tool\" or a system's name",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(refused(text), expected, "{text}");
    }
}

#[test]
fn an_object_outside_the_grid_is_refused() {
    assert_eq!(
        refused(&one(
            r#"{ "type": "button", "at": [18, 0], "size": [3, 2], "behavior": "tool.prepare" }"#
        )),
        "object 1 (button): outside the grid of 20 × 10 cells"
    );
    assert_eq!(
        refused(&one(
            r#"{ "type": "button", "at": [0, 10], "size": [3, 2], "behavior": "tool.prepare" }"#
        )),
        "object 1 (button): outside the grid of 20 × 10 cells"
    );
    // Touching the last cell is inside.
    parse_run_screen(&one(
        r#"{ "type": "button", "at": [17, 8], "size": [3, 2], "behavior": "tool.prepare" }"#,
    ))
    .unwrap();
}

#[test]
fn an_object_below_its_minimum_is_refused() {
    let cases = [
        (
            r#"{ "type": "button", "at": [0, 0], "size": [2, 1], "behavior": "tool.prepare" }"#,
            "button's 3 × 2",
        ),
        (
            r#"{ "type": "recipe_button", "at": [0, 0], "size": [3, 2], "behavior": "tool.run_recipe", "recipe": "descum", "asked": "table" }"#,
            "recipe button's 8 × 4",
        ),
        (
            r#"{ "type": "recipe_select", "at": [0, 0], "size": [8, 1], "behavior": "tool.run_recipe" }"#,
            "recipe selector's 5 × 4",
        ),
        (
            r#"{ "type": "recipe_select", "at": [0, 0], "size": [15, 3], "behavior": "tool.run_recipe", "asked": "table" }"#,
            "recipe selector's 16 × 4",
        ),
        (
            r#"{ "type": "variables", "at": [0, 0], "size": [9, 2], "rows": [
                { "name": "P", "readback": "chamber.g_chamber.pressure" },
                { "name": "F", "readback": "chamber.g_fore.pressure" } ] }"#,
            "variable table's 9 × 3",
        ),
        (
            r#"{ "type": "status", "at": [0, 0], "size": [7, 1], "owner": "tool" }"#,
            "status line's 8 × 1",
        ),
    ];
    for (object, min) in cases {
        let text = refused(&one(object));
        assert!(
            text.ends_with(&format!("smaller than a {min} cells")),
            "{text}"
        );
    }
}

#[test]
fn objects_that_overlap_are_refused() {
    let text = r#"{ "grid": [20, 10], "objects": [
        { "type": "status", "at": [0, 0], "size": [8, 2], "owner": "tool" },
        { "type": "button", "at": [4, 4], "size": [3, 2], "behavior": "tool.prepare" },
        { "type": "button", "at": [7, 1], "size": [3, 2], "behavior": "tool.shut_down" } ] }"#;
    assert_eq!(
        refused(text),
        "object 3 (button): overlaps object 1 (status line)"
    );
    // Side by side is not an overlap.
    let text = text.replace("[7, 1]", "[8, 1]");
    parse_run_screen(&text).unwrap();
}

#[test]
fn a_place_is_checked_without_the_object_itself() {
    let screen = parse_run_screen(DEMO_RUN_SCREEN).unwrap();
    let prepare = &screen.objects[0];
    // One cell right, onto its own old place: allowed.
    assert_eq!(
        screen.place_problem(Some(0), &prepare.kind, [3, 2], prepare.size),
        None
    );
    // Onto Shut down.
    assert_eq!(
        screen.place_problem(Some(0), &prepare.kind, [10, 2], prepare.size),
        Some("overlaps object 2 (button)".into())
    );
    // A new object where Prepare is.
    let new = RunObject {
        at: [2, 2],
        size: [3, 2],
        kind: prepare.kind.clone(),
    };
    assert_eq!(
        screen.place_problem(None, &new.kind, new.at, new.size),
        Some("overlaps object 1 (button)".into())
    );
}

#[test]
fn an_object_whose_names_have_gone_is_marked() {
    assert_eq!(
        marks(r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "tool.purge" }"#),
        vec![("there is no behavior `tool.purge`".into(), false)]
    );
    assert_eq!(
        marks(
            r#"{ "type": "recipe_button", "at": [0, 0], "size": [3, 2], "behavior": "tool.run_recipe", "recipe": "nitride" }"#
        ),
        vec![("there is no recipe `nitride`".into(), false)]
    );
    assert_eq!(
        marks(
            r#"{ "type": "recipe_button", "at": [0, 0], "size": [3, 2], "behavior": "tool.run_recipe", "recipe": "broken" }"#
        ),
        vec![("step 1 (Etch): time is missing".into(), false)]
    );
    assert_eq!(
        marks(
            r#"{ "type": "variables", "at": [0, 0], "size": [9, 3], "rows": [
                { "name": "P", "readback": "chamber.g_chamber.pressure" },
                { "name": "Speed", "readback": "chamber.tmp.speed" } ] }"#
        ),
        vec![(
            "row 2 (Speed): there is no reading `chamber.tmp.speed`".into(),
            false
        )]
    );
    assert_eq!(
        marks(r#"{ "type": "status", "at": [0, 0], "size": [8, 1], "owner": "gasbox" }"#),
        vec![("there is no system `gasbox`".into(), false)]
    );
}

#[test]
fn a_button_on_the_wrong_kind_of_behavior_refuses_a_save() {
    assert_eq!(
        marks(
            r#"{ "type": "button", "at": [0, 0], "size": [3, 2], "behavior": "tool.run_recipe" }"#
        ),
        vec![(
            "`tool.run_recipe` runs a recipe; use a recipe button or a recipe selector".into(),
            true
        )]
    );
    assert_eq!(
        marks(
            r#"{ "type": "recipe_select", "at": [0, 0], "size": [8, 4], "behavior": "tool.prepare" }"#
        ),
        vec![("`tool.prepare` takes no recipe".into(), true)]
    );
    assert_eq!(
        marks(
            r#"{ "type": "recipe_button", "at": [0, 0], "size": [3, 2], "behavior": "chamber.vent", "recipe": "descum" }"#
        ),
        vec![("`chamber.vent` takes no recipe".into(), true)]
    );
}

#[test]
fn the_other_objects_of_a_marked_screen_are_not_marked() {
    let mut screen = parse_run_screen(DEMO_RUN_SCREEN).unwrap();
    if let ObjectKind::RecipeButton { recipe, .. } = &mut screen.objects[3].kind {
        *recipe = "gone".into();
    }
    let problems = check_run_screen(&screen, &Demo);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].object, 3);
}

#[test]
fn a_selectors_split_is_kept_and_checked() {
    let with = |list: &str, asked: &str, width: u16| {
        one(&format!(
            r#"{{ "type": "recipe_select", "at": [0, 0], "size": [{width}, 4], "behavior": "tool.run_recipe", "asked": "{asked}"{list} }}"#
        ))
    };
    // Kept through a write and a read.
    let screen = parse_run_screen(&with(r#", "list": 6"#, "table", 16)).unwrap();
    let ObjectKind::RecipeSelect { list, .. } = &screen.objects[0].kind else {
        panic!("a selector");
    };
    assert_eq!(*list, Some(6));
    assert!(screen.to_json().contains(r#""list": 6"#));
    assert_eq!(parse_run_screen(&screen.to_json()).unwrap(), screen);
    // Half and half when left out.
    let screen = parse_run_screen(&with("", "table", 16)).unwrap();
    assert!(!screen.to_json().contains("list"));
    // Only beside values on the object, at least 5 cells, whole cells.
    assert_eq!(
        refused(&with(r#", "list": 6"#, "prompt", 16)),
        "object 1 (recipe_select): `list` goes with `\"asked\": \"table\"`: it is the list's share beside the values"
    );
    assert_eq!(
        refused(&with(r#", "list": 4"#, "table", 16)),
        "object 1 (recipe_select): `list` must be at least 5 cells"
    );
    assert_eq!(
        refused(&with(r#", "list": 6.5"#, "table", 16)),
        "object 1 (recipe_select): `list` must be a whole number of cells"
    );
    // The values keep their 8 cells beside it.
    assert_eq!(
        refused(&with(r#", "list": 10"#, "table", 17)),
        "object 1 (recipe_select): the asked values need 8 cells beside a list of 10"
    );
    parse_run_screen(&with(r#", "list": 10"#, "table", 18)).unwrap();
}
