# Phase E reproduction notes

[Simulator](R18.md) · [Trials](R19.md) · [RIE](R20.md) · [Evaporator](R21.md) · [Verification](R22.md)

## Baseline

Linux, rustc 1.101.0, offline cached dependencies and disposable git archives of 54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac. Use separate build directories for modified copies. Shared artifacts initially included an extra probe in the baseline count. The final rerun rebuilt the affected tests and contained no review probes. No hardware, production station, approval operation or generated report edit.

```sh
CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 cargo test --locked -j2 -p vc-sim -p vc-trials -p vc-simview -p vc-rt -p xtask
cargo run --locked --release -j5 -p xtask -- trials --check
```

Both exited zero. 522 passed, zero failed or ignored. Concurrent local work makes elapsed times unsuitable for CI budget claims.

| Tool | Trials | Reported seconds | Cells | Detected hazard | Detected away from rest | Silent | Detected at rest | Masked |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| RIE | 38,269 | 500 | 1,393 | 15 | 164 | 101 | 281 | 832 |
| Evaporator | 8,249 | 319 | 565 | 2 | 1 | 39 | 74 | 449 |

Both tools had zero hangs (X). H denotes a detected hazard. The check matched the stored classes and Linux documents. Count the two named Silent cases separately. Four no-fault references also score Silent, gas_off and tool.shut_down on RIE and cool_down and regenerate on the evaporator. These counts describe deterministic coverage and cannot estimate fault probability.

### Individual timelines

Run from baseline root after the release build.

```sh
target/release/xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_rough:stuck @ n4+50%'
target/release/xtask trials --tool rie --cell 'chamber.process[descum] / chamber.g_chamber:pump_off @ before'
target/release/xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:dead @ s4.n4'
target/release/xtask trials --tool rie --cell 'chamber.pump_down / chamber.tmp:stalled @ n8'
target/release/xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_chamber:dead @ before'
target/release/xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.v_regen:stuck @ n7'
target/release/xtask trials --tool evaporator --cell 'chamber.park_dome / bus:lost @ n2'
target/release/xtask trials --tool evaporator --cell 'chamber.park_dome / chamber.dome:runs_on @ before'
```

In order, D, detected hazard, S, detected away from rest, S, S, detected away from rest, D. See R20–21 for the sensor, command and residual state distinctions.

## Reviewer probes

In a fresh disposable archive append the following fragments to the indicated integration tests. First copy the original judge.rs to review_bound.rs in the same folder and vc-rt/tests/evaporator.rs to its sibling review_evap.rs. The observation limit deliberately stops a still-active simulated wait. All six probes passed, including the expected panic. The tests reproduce current behaviour, so a correction should change their expectations.

```sh
cargo test --locked -p vc-trials --test on_plant --test judge review_ -- --nocapture
cargo test --locked -p vc-trials --test review_bound review_bound
cargo test --locked -p vc-rt --test review_evap review_ -- --nocapture --test-threads=1
```

### crates/vc-trials/tests/on_plant.rs

```rust
#[test]
fn review_mid_move() {
    let mut r = rig(EVAPORATOR_BUS, EVAPORATOR_DEVICES);
    let n = r.device("chamber.crucible");
    let at_one = r.actuals.pocket_on_plant(n,1).unwrap();
    let sensor = |r: &Rig| ["di_105.crucible_index","di_105.crucible_bit_1",
        "di_106.crucible_bit_2","di_106.crucible_bit_3"]
        .map(|s| r.image[r.bus.signal(s).unwrap()]);
    r.seconds(1);
    r.sim.read_inputs(&mut r.image);
    assert_eq!(sensor(&r),[1,1,0,0]);
    assert!(at_one.holds(&r.now));
    r.set("do_110.crucible_on",1);
    r.seconds(2);
    r.set("do_110.crucible_on",0);
    r.seconds(1);
    r.sim.read_inputs(&mut r.image);
    assert_eq!(sensor(&r),[0,0,0,0]);
    assert!(at_one.holds(&r.now));
}

```

### crates/vc-trials/tests/judge.rs

```rust
#[test]
fn review_short_dwell() {
    let (bench, def) = (demo(), def());
    let judge = Judge::new(&bench, &def).unwrap();
    let mut plan = planned(&bench,&def).into_iter()
        .find(|p| p.name=="tool.shut_down").unwrap();
    for seconds in [30,1] {
        plan.dwell_s = Some(seconds);
        let run = judge.reference(&plan).unwrap();
        let seen = judge.trial(&run,point(&run,"before"),&[]).unwrap();
        println!("{seconds}s {:?} {:?}",run.seen.class(),judge.said(&seen));
        let last = run.seen.denied.iter().map(|d|d.cycle).max().unwrap() as u64;
        assert_eq!(last-run.reference.cycles,bench.cycles(30000));
        assert!(seen.denied.is_empty());
        assert_eq!(run.reference.dwell,bench.cycles(u64::from(seconds)*1000));
    }
}

```

### crates/vc-trials/tests/review_bound.rs

```rust
#[test]
#[should_panic(expected="review observation limit reached")]
fn review_bound() {
    let wait = r#"{ "setting": "crossover_pressure" } } ],
            "timeout_ms": 60000 }"#;
    let bench = changed("chamber",wait,r#"0.00001 } ] }"#);
    let plan = planned(&bench,&def()).into_iter()
        .find(|p|p.name=="chamber.pump_down").unwrap();
    let mut watched = 0;
    let _ = bench.reference(&plan.case,|rig| {
        watched += 1;
        if watched==20000 {
            assert!(rig.status(&plan.case.run).run.is_active());
            panic!("review observation limit reached");
        }
    });
}

```

### crates/vc-rt/tests/review_evap.rs

```rust
fn truth(r: &mut Rig, kind: vc_sim::PartKind, name: &str, field: &str) -> f64 {
    let sim = r.task.backend_mut();
    let desc = sim.describe(&r.bus);
    let i = desc.value(kind,name,field).unwrap();
    let mut now = desc.snapshot();
    sim.plant(&mut now);
    now.values[i]
}
#[test]
fn review_cold_regen() {
    let mut r = Rig::at_high_vacuum();
    r.mode(Mode::Manual);
    r.blocked(REGEN,DeviceCommand::Open);
    r.hand(HIVAC,DeviceCommand::Close);
    r.hand(REGEN,DeviceCommand::Open);
    let k = truth(&mut r,vc_sim::PartKind::CryoPump,"do_108.cryo_compressor","temperature");
    let pos = truth(&mut r,vc_sim::PartKind::Valve,"do_108.regen","position");
    println!("temperature {k} K, regen {pos}");
    assert!(k<25. && pos>0.);
}
#[test]
fn review_run_on() {
    let mut r = Rig::new();
    r.hand(POWER,DeviceCommand::SwitchOn);
    r.hand(DOME,DeviceCommand::StartAt(30.));
    r.seconds(10.);
    r.fault("ao_104.dome_speed",FaultKind::RunsOn,None);
    r.hand(DOME,DeviceCommand::Stop);
    for _ in 0..6 {
        r.seconds(1.);
        let rpm=truth(&mut r,vc_sim::PartKind::Drive,"ao_104.dome_speed","speed");
        println!("{:?}, {rpm} rpm",r.dome());
        assert!(rpm>0.);
    }
}
#[test]
fn review_parking() {
    let mut r = Rig::new();
    r.fault("ao_104.dome_speed",FaultKind::RunsOn,None);
    r.start("park_dome");
    let n = r.owner().0;
    for i in 1..=6000 {
        r.seconds(0.01);
        if !r.snap.owners[n].run.is_active() {
            let speed = |r: &mut Rig| truth(r,vc_sim::PartKind::Drive,"ao_104.dome_speed","speed");
            println!("cycle {i} {:?} {:?} {:?}, {} rpm",r.snap.owners[n].run.clone(),r.dome(),r.contactor(),speed(&mut r));
            assert_eq!(r.snap.owners[n].run,RunStatus::Succeeded);
            assert_eq!(r.dome(),DriveState::Parked);
            assert!(speed(&mut r)>0.);
            r.seconds(30.);
            println!("after dwell {:?}, {} rpm",r.dome(),speed(&mut r));
            assert_eq!(r.dome(),DriveState::Fault);
            return;
        }
    }
    panic!("did not finish")
}

```

## Historical recipe comparison

Extract 4ae16d0281ca1927b7260b5963f7e838f60217ea into old and the review baseline into src. Add the same example below to both. In each run `cargo build -j3 --locked --release -p vc-rt --example phase_e --example sim_cost`. Use separate default target directories. Run the Python comparator from their common parent.

Output `129333 0 0 0` means 129,333 paired lines, no differences and both processes successful. In order the routes took 15,095 and 15,099 cycles for descum, 30,794 for ar_points, 38,213 for o2_points and 15,064 and 15,068 for oxide_etch. This compares emitted records with default inputs. It excludes unprinted state, real I/O, UI and storage.

For cost run `target/release/examples/sim_cost 10` and repeat with trailing `evaporator`. Task/simulator microseconds per cycle were 4.13/0.77 and 3.56/0.64 on old, 4.14/0.76 and 3.55/0.63 on src. This is throughput in simulation.

### crates/vc-rt/examples/phase_e.rs

```rust
use std::io::{BufWriter, Write};
use vc_api::{Command, CommandResult, CycleStats, Request, Snapshot, behavior::*, local};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES, check_recipe,
    parse_recipe, resolve, resolve_behaviors, resolve_devices,
};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;
fn main() {
    let bus = resolve("bus", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let dev = resolve_devices("devices", DEMO_DEVICES, &bus).unwrap();
    let sources = DEMO_BEHAVIORS.map(|(owner, text)| BehaviorSource {
        owner,
        text,
        file: owner,
    });
    let bs = resolve_behaviors(&sources, &dev, &bus).unwrap();
    let desc = vc_io::describe_tool(&bus, &dev, &bs);
    let mut out = BufWriter::new(std::io::stdout().lock());
    for (owner, method, name) in [
        ("chamber", "process", "descum"),
        ("tool", "run_recipe", "descum"),
        ("chamber", "flow_check_ar", "ar_points"),
        ("chamber", "flow_check_o2", "o2_points"),
        ("chamber", "process", "oxide_etch"),
        ("tool", "run_recipe", "oxide_etch"),
    ] {
        let sim = SimBackend::new(&bus, true);
        let mut plant = sim.describe(&bus).snapshot();
        let mut snap = Snapshot::for_description(&desc);
        let mut task = CyclicTask::with_behaviors(sim, &bus, &dev, &bs, 100.);
        let (mut client, mut core) = local::link(desc.clone(), 4);
        task.set_events(core.take_events().unwrap());
        task.set_rows(core.take_rows().unwrap());
        let mut feed = client.take_feed().unwrap();
        let mut count = 0;
        let mut step = |t: &mut CyclicTask<SimBackend>, cmd: Option<Command>, n: usize| {
            let mut results = Vec::new();
            t.step(
                cmd.map(|c| Request::new(1, c)),
                CycleStats::default(),
                &mut snap,
                &mut results,
            );
            t.backend().plant(&mut plant);
            count += 1;
            writeln!(
                out,
                "{count} {snap:?} {plant:?} {results:?} {:?} {:?}",
                feed.events().collect::<Vec<_>>(),
                feed.rows().collect::<Vec<_>>()
            )
            .unwrap();
            if cmd.is_some() {
                assert_eq!(results[0].result, CommandResult::Applied);
            }
            snap.owners[n].run
        };
        for _ in 0..50 {
            step(&mut task, None, 0);
        }
        for o in &bs.owners {
            if let Owner::System(system) = o.owner {
                step(
                    &mut task,
                    Some(Command::System {
                        system,
                        mode: Mode::Behavior,
                    }),
                    0,
                );
            }
        }
        let mut runs = vec![];
        if owner == "chamber" {
            runs.push(("chamber", "pump_down", None));
        }
        runs.push((owner, method, Some(name)));
        for (o, m, r) in runs {
            let n = desc.owners.iter().position(|v| v.name == o).unwrap();
            let b = desc.owners[n]
                .behaviors
                .iter()
                .position(|v| v.name == m)
                .unwrap();
            let recipe = r.map(|id| {
                let (_, text) = DEMO_RECIPES.iter().find(|(s, _)| *s == id).unwrap();
                let checked = check_recipe(&parse_recipe(text).unwrap(), &bs).unwrap();
                let key = RecipeKey(1);
                let mut load = Load {
                    version: 0,
                    entries: vec![],
                    states: vec![],
                    settings: vec![],
                    recipes: vec![RecipeEntry {
                        system: checked.system,
                        table: Some(checked.table(key).unwrap()),
                    }],
                    result: None,
                };
                task.load(&mut load);
                assert!(!matches!(load.result, Some(Err(_))));
                key
            });
            let cmd = Command::Behavior {
                owner: bs.owners[n].owner,
                behavior: BehaviorId(b as u8),
                action: BehaviorAction::Start,
                recipe,
            };
            let mut state = step(&mut task, Some(cmd), n);
            for _ in 0..60000 {
                if !state.is_active() {
                    break;
                }
                state = step(&mut task, None, n);
            }
            assert_eq!(state, RunStatus::Succeeded);
        }
        for _ in 0..3000 {
            step(&mut task, None, 0);
        }
        eprintln!("{owner}.{method} {name} {count}");
    }
}

```

### check.py

```python
from subprocess import Popen,PIPE
from itertools import zip_longest
a,b=[Popen([r+'/target/release/examples/phase_e'],stdout=PIPE,stderr=open(r+'.log','w')) for r in ('old','src')]
different=0
for n,(x,y) in enumerate(zip_longest(a.stdout,b.stdout),1):
 if x!=y:
  if different==0:
   i=next(i for i,(u,v) in enumerate(zip_longest(x or b'',y or b'')) if u!=v)
   print('first mismatch',n,i,(x or b'')[max(0,i-60):i+90],(y or b'')[max(0,i-60):i+90],flush=True)
  different+=1
print(n,different,a.wait(),b.wait())

```

## Register derivation

Run each Python 3.11+ fragment at the baseline repository root with docs/review/reviews present. They regenerate only the linked review CSVs. Cause codes are reviewer interpretations of first worst timelines. Check the other point classes before generalising. The inventory counts source patterns, including helper files, independently of test execution.

### [Cell ledger](phase-e-cells.csv)

```python
import csv,re,tomllib,collections
def cause(tool,n,f,c,b):
 f=f.removeprefix('chamber.')
 if tool=='evaporator':
  if f=='bus:lost':return 'E'
  if f.endswith(':stuck') or f=='plant:air_lost':return 'C'
  if f=='v_hivac:leaks_by=1' and n in ('cool_down','regenerate'):return 'D'
  if f=='g_chamber:dead' and n=='pump_down' or f in ['g_cryo:dead','g_cryo:frozen']:return 'B'
  return 'A'
 if n not in ('pump_down','vent','process','leak_check','flow_check_ar','flow_check_o2'):return 'other'
 if 'does not leave v_rough closed' in b:return 'A'
 if 'does not leave v_gate closed' in b:return 'K' if n=='vent' else 'B'
 if 'passing_sccm' in f:return 'E'
 if f in ['v_fore:stuck','v_o2:stuck']:return 'F'
 if n=='process' and f.startswith('match') and 's2.n47' not in b:return 'G'
 if n=='process' and 'delivers_pct' in f:return 'H'
 if n=='process' and f.endswith(':pump_off'):return 'I'
 if f=='v_rough[di.ch2]:force=1':return 'J'
 if f=='v_gate:leaks_by=1':return 'L'
 if f.startswith('g_chamber:') and (n.startswith('flow_') or n in ['pump_down','leak_check']) and (f.endswith(('dead','-0.5')) or (n.startswith('flow_') and f.endswith('frozen'))):return 'D'
 if n=="leak_check" and f=="v_gate[di.ch3]:force=1":return "M"
 if 'chamber says ' in b:return 'C'
 return 'M'
with open('docs/review/reviews/phase-e-cells.csv','w') as f:
 w=csv.writer(f,lineterminator='\n')
 w.writerow(['tool','behavior','fault','class','first_worst','point_classes','cause_inferred','timeline_line','worst_point_evidence'])
 for tool in ['rie','evaporator']:
  a=tomllib.load(open('docs/trials/'+tool+'.approved','rb'))
  s=open('docs/trials/'+tool+'.md').read()
  tally=collections.Counter();cc=collections.Counter();pp=collections.Counter(); overlap=0
  for b in a['behavior']:
   name=b['name']
   for fault,v in b['cells'].items():
    c,points=v.split()
    assert len(points)==len(b['points']) and c==min(points,key='XHRSDM'.index)
    cc[c]+=1;pp.update(points)
    if c in 'DM':continue
    point=b['points'][points.index(c)]
    head=f'### `{name} / {fault} @ {point}`'
    offset=s.index(head)
    body=s[offset:].split('\n##',1)[0]
    assert '`'+points+'`' in body
    k=cause(tool,name.split('[')[0].removeprefix('chamber.'),fault,c,body)
    tally[k]+=1
    if tool=='rie' and k in 'AB' and 'S' in points:overlap+=1
    evidence=[l.strip() for l in body.splitlines() if any(word in l for word in ['holds for','does not leave','but not on the plant','but not by its reading','end  behind '])]
    w.writerow([tool,name,fault,c,point,points,k,s[:offset].count('\n')+1,' | '.join(evidence[:3])])
  print(tool,tally,cc,pp,overlap)

```

### [Test inventory](phase-e-tests.csv)

```python
from pathlib import Path
import re,subprocess,csv,collections
paths=subprocess.check_output(['git','ls-files','*.rs'],text=True).splitlines()
rows=[]
for p in paths:
 s=Path(p).read_text()
 tests=re.findall(r'^\s*#\[test\]\s*$',s,re.M)
 ignored=re.findall(r'^\s*#\[ignore[^\n]*\]\s*$',s,re.M)
 inline=re.findall(r'^\s*#\[cfg\(test\)\]',s,re.M)
 if '/tests/' in p or inline or tests or ignored:
  rows.append([p,'integration' if '/tests/' in p else 'inline',len(tests),len(ignored),len(inline),'yes' if 'feature = "igh"' in s else ''])
with open('docs/review/reviews/phase-e-tests.csv','w') as f:
 w=csv.writer(f,lineterminator='\n')
 w.writerow(['path','location','test_attributes','ignore_attributes','cfg_test_blocks','mentions_igh_feature'])
 w.writerows(rows)
for k in ['inline','integration']:
 g=[r for r in rows if r[1]==k]
 print(k,len(g),[sum(r[i] for r in g) for i in (2,3,4)])
print(len(paths))

```
