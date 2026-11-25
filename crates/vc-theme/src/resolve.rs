//! Inheritance, references, and the ramp: from a [`ThemeSource`] to a
//! [`Theme`].

use std::collections::BTreeMap;

use egui::Color32;

use crate::tokens::{COLOR_TOKENS, METRIC_TOKENS, RAMP_STEPS, Ramp};
use crate::{
    BUILTIN_NAMES, Theme, ThemeError, ThemeSource, builtin_source, parse_hex, ramp_from_seed,
};

/// A resolved theme with the warnings found on the way: unknown keys in any
/// file of the chain, and contrast below 4.5:1.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub theme: Theme,
    pub warnings: Vec<String>,
}

/// Resolve `source` against the built-in themes only.
pub fn resolve_builtin(source: &ThemeSource) -> Result<Resolved, ThemeError> {
    resolve(source, &|_| None)
}

/// Resolve `source`. `find` supplies the themes named as a base other than
/// the built-in ones (user themes). The chain of bases must end at a
/// built-in theme; a loop or a missing base is an error.
pub fn resolve(
    source: &ThemeSource,
    find: &dyn Fn(&str) -> Option<ThemeSource>,
) -> Result<Resolved, ThemeError> {
    // The chain, leaf first.
    let mut chain = vec![source.clone()];
    loop {
        let last = &chain[chain.len() - 1];
        let Some(base) = last.base.clone() else { break };
        let key = base.to_lowercase();
        // Built-in themes have no base, so they cannot close a loop; a user
        // theme may even carry a built-in's name (an exported template).
        if !BUILTIN_NAMES.contains(&key.as_str())
            && chain.iter().any(|s| s.name.to_lowercase() == key)
        {
            let path: Vec<&str> = chain.iter().map(|s| s.name.as_str()).collect();
            return Err(ThemeError::new(
                &source.file,
                Some("base"),
                format!("base loop: {} -> {base}", path.join(" -> ")),
            ));
        }
        // Built-in names win, so a user theme cannot shadow what the
        // chain must end at.
        let next = if BUILTIN_NAMES.contains(&key.as_str()) {
            builtin_source(&key)
        } else {
            find(&base)
        };
        match next {
            Some(next) => chain.push(next),
            None => {
                return Err(ThemeError::new(
                    &last.file,
                    Some("base"),
                    format!("base theme `{base}` not found"),
                ));
            }
        }
    }
    if !chain[chain.len() - 1].builtin {
        let root = &chain[chain.len() - 1];
        return Err(ThemeError::new(
            &root.file,
            Some("base"),
            format!(
                "`{}` has no base: the chain of bases must end at a built-in theme",
                root.name
            ),
        ));
    }
    chain.reverse();

    let mut colors: BTreeMap<&str, (&str, &str)> = BTreeMap::new(); // path -> (text, file)
    let mut metrics: BTreeMap<&str, f32> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut ramps: [[Option<Color32>; 10]; 2] = [[None; 10]; 2];
    for layer in &chain {
        for (path, text) in &layer.colors {
            colors.insert(path, (text, &layer.file));
        }
        for (path, value) in &layer.metrics {
            metrics.insert(path, *value);
        }
        for (ramp, written) in ramps.iter_mut().zip([&layer.accent, &layer.neutral]) {
            if let Some(seed) = written.seed.as_deref().and_then(parse_hex) {
                *ramp = ramp_from_seed(seed).map(Some);
            }
            for (step, text) in &written.steps {
                if let (Some(i), Some(color)) =
                    (RAMP_STEPS.iter().position(|s| s == step), parse_hex(text))
                {
                    ramp[i] = Some(color);
                }
            }
        }
        warnings.extend(
            layer
                .warnings
                .iter()
                .map(|w| format!("{}: {w}", layer.file)),
        );
    }

    let file = source.file.as_str();
    let mut theme = Theme {
        name: source.name.clone(),
        ..Theme::default()
    };
    for (which, ramp) in ["accent", "neutral"].into_iter().zip(ramps) {
        let mut steps = [Color32::TRANSPARENT; 10];
        for (i, step) in ramp.iter().enumerate() {
            steps[i] = step.ok_or_else(|| {
                ThemeError::new(
                    file,
                    Some(&format!("{which}.{}", RAMP_STEPS[i])),
                    format!("missing: give a `seed` or all ten steps for `{which}`"),
                )
            })?;
        }
        if which == "accent" {
            theme.accent = Ramp(steps);
        } else {
            theme.neutral = Ramp(steps);
        }
    }

    let mut cx = Cx {
        colors: &colors,
        accent: theme.accent,
        neutral: theme.neutral,
        done: BTreeMap::new(),
        stack: Vec::new(),
        file,
    };
    for path in COLOR_TOKENS {
        let value = cx.color(path)?;
        if let Some(slot) = theme.color_slot(path) {
            *slot = value;
        }
    }
    for path in METRIC_TOKENS {
        let value = metrics.get(path).copied().ok_or_else(|| {
            ThemeError::new(file, Some(path), "missing, and no base theme gives it")
        })?;
        if let Some(slot) = theme.metric_slot(path) {
            *slot = value;
        }
    }

    warnings.extend(theme.contrast_warnings());
    Ok(Resolved { theme, warnings })
}

struct Cx<'a> {
    colors: &'a BTreeMap<&'a str, (&'a str, &'a str)>,
    accent: Ramp,
    neutral: Ramp,
    done: BTreeMap<String, Color32>,
    stack: Vec<String>,
    file: &'a str,
}

impl Cx<'_> {
    /// The value of the colour token `path`, following references.
    fn color(&mut self, path: &str) -> Result<Color32, ThemeError> {
        if let Some(c) = self.done.get(path) {
            return Ok(*c);
        }
        if self.stack.iter().any(|p| p == path) {
            let mut loop_ = self.stack.clone();
            loop_.push(path.to_owned());
            return Err(ThemeError::new(
                self.file,
                Some(path),
                format!("reference loop: {}", loop_.join(" -> ")),
            ));
        }
        let Some((text, from)) = self.colors.get(path).copied() else {
            return Err(ThemeError::new(
                self.file,
                Some(path),
                "missing, and no base theme gives it",
            ));
        };
        self.stack.push(path.to_owned());
        let value = match text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
            Some(target) => self.reference(path, target.trim(), from)?,
            None => parse_hex(text).ok_or_else(|| {
                ThemeError::new(
                    from,
                    Some(path),
                    format!("`{text}` is not a colour: use `#rrggbb`, `#rrggbbaa`, or `{{token}}`"),
                )
            })?,
        };
        self.stack.pop();
        self.done.insert(path.to_owned(), value);
        Ok(value)
    }

    fn reference(&mut self, path: &str, target: &str, from: &str) -> Result<Color32, ThemeError> {
        for (name, ramp) in [("accent", self.accent), ("neutral", self.neutral)] {
            if let Some(step) = target.strip_prefix(name).and_then(|t| t.strip_prefix('.')) {
                return step
                    .parse::<u16>()
                    .ok()
                    .and_then(|n| ramp.step(n))
                    .ok_or_else(|| {
                        ThemeError::new(
                            from,
                            Some(path),
                            format!("`{{{target}}}`: the steps of `{name}` are 50, 100, 200 … 900"),
                        )
                    });
            }
        }
        if !COLOR_TOKENS.contains(&target) {
            return Err(ThemeError::new(
                from,
                Some(path),
                format!("`{{{target}}}` is not a colour token"),
            ));
        }
        self.color(target)
    }
}
