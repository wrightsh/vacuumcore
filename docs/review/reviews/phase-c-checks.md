# Phase C execution evidence

Codex, 2026-12-31. [R01 environment](R01.md), Linux x86_64, Rust 1.101.0, default features. HEAD `54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac` matched the baseline. No product differences. Used an archive, isolated HOME, copied Cargo registry, offline resolution and disposable test directories. No real backend, GUI, physical signals or deployed data. No changes to approved outputs.

## Unmodified rerun

```sh
export CARGO_NET_OFFLINE=true CARGO_PROFILE_TEST_DEBUG=0
cargo test --locked -j4 -p vc-gateway -p vc-api -p vc-bt -p vc-system -p vc-rt -p vc-config
```

The initial build overlapped preparation of an R09 probe. The figures here come from the separate rerun with the original source restored. 73 test summaries, 1,024 passed, zero failed, one ignored (target row-cost measurement). The suites overlap R01. A passing diagnostic below establishes that it ran, including when it exposes a defect.

## Reproducing diagnostics

All 11 probes completed in the combined rerun. Each test uses the fixture described in its linked brief. For the alternate Service submission in review_slot, change only the submit caller from admin() to service(), retaining Admin for the edit.

Only in a second disposable copy of the same commit, append each Rust block to the file named above it. Use the existing helper modules. Run these from the copy with the environment above. Tests use synthetic sessions and the simulator. Seat timing depends on scheduling. Use the cycle numbers for ordering, since accelerated cycles can produce estimated event times earlier than submission timestamps.

```sh
cargo test --locked -p vc-gateway --test interlocks --test behaviors --test recipes --test settings review_ -- --nocapture --test-threads 1
cargo test --locked -p vc-rt --test systems review_ -- --nocapture --test-threads 1
```

| Review | Observations |
|---|---|
| [R09](R09.md) | review_session and review_seat compare logout, history pressure, stall and close |
| [R10](R10.md) | review_tree_events and review_tool_observation compare acknowledgement and fault ordering |
| [R11](R11.md) | review_cleanup, review_abort_boundary and review_end_cycle compare residual output and interruption |
| [R12](R12.md) | review_settings_order, review_running_unpolled, review_pending_recipe and review_slot compare applied and recorded revisions |

### crates/vc-gateway/tests/interlocks.rs

```rust
#[test]
fn review_session() {
    for count in [0,9999,10000] {
        let mut r = rig("");
        let gate = "chamber.v_gate";
        let on = r.latch(gate,InterlockAction::Override);
        let seq=r.gateway.submit(&service(),None,on).unwrap();
        let nobody=Session::nobody();
        for _ in 0..count { assert!(r.gateway.submit(&nobody,None,on).is_err()); }
        let n=r.gateway.entries_written();
        r.gateway.session_changed(&nobody,"logout");
        r.cycles(5);
        println!("denials={count} override={} record={} new entries={}",r.overridden(gate),
            r.gateway.records().iter().any(|x|x.seq==seq),r.gateway.entries_written()-n);
    }
    let mut r=rig("");
    let gate="chamber.v_gate";
    let open=r.device(gate,DeviceCommand::Open);
    r.gateway.submit(&service(),None,open).unwrap();
    r.gateway.session_changed(&Session::nobody(),"logout");
    r.cycles(100);
    println!("after logout {:?} {:?}",r.valve(gate),r.gateway.records().back().unwrap().result);
}

#[test]
fn review_seat() {
    use vc_gateway::{Seat,CommandLog};
    use std::{fs,time::Duration};
    for leave in [true,false] {
        let dir=std::env::temp_dir().join(format!("seat-{}-{leave}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut r=rig("");
        let cmd=r.device("chamber.v_gate",DeviceCommand::Open);
        r.gateway.set_log(CommandLog::start(&dir).unwrap());
        let mut seat=Seat::new(r.gateway);
        let closer=seat.closer();
        seat.submit(&service(),None,cmd).unwrap();
        if leave {seat.leave();}
        r.core.exchange(|req,snap,mut out|r.task.step(req,CycleStats::default(),snap,&mut out));
        let read=||fs::read_dir(&dir).unwrap().flatten().map(|f|fs::read_to_string(f.path()).unwrap()).collect::<String>();
        std::thread::sleep(Duration::from_secs(2));
        println!("left={leave} before={}",read().lines().filter(|s|s.contains("valve.open")).count());
        println!("closed={}",matches!(closer.close(Duration::from_millis(500)),vc_gateway::Closed::Now(_)));
        if !leave {seat.end();}
        for s in read().lines().filter(|s|s.contains("valve.open")||s.contains("shutdown")){println!("{s}");}
    }
}
```

### crates/vc-rt/tests/systems.rs

```rust
#[test]
fn review_tree_events() {
    for name in ["open_rough","twice","halt_on_ack"] {
        let mut r=rig();
        r.behavior_mode();
        let (mut client,mut core)=vc_api::local::link(r.description.clone(),64);
        r.task.set_events(core.take_events().unwrap());
        let halt=name=="halt_on_ack";
        r.start("chamber",if halt {"open_rough"} else {name});
        if halt {r.stop("chamber");}
        r.steps(100);
        println!("{name} {:?} {:?} lost={}",r.owner("chamber").run,
                 r.valve("chamber.v_rough"),r.snap.events_lost);
        for e in client.events(){println!("{} {:?}",e.cycle,e.kind);}
    }
}

#[test]
fn review_tool_observation() {
    for wait in [0,1] {
        let mut r=tooled();
        r.start("chamber","claim");
        r.steps(2);
        r.fault_rough();
        r.steps(wait);
        println!("wait={wait} fault={} prior={:?}",r.is_fault("chamber.v_rough"),r.state("chamber"));
        let result=r.start("tool","check_vacuum");
        println!("{result:?} tool={:?} chamber={:?}",r.owner("tool").run,r.state("chamber"));
    }
}

#[test]
fn review_cleanup() {
    for hold in [false,true] {
        let cfg=if hold { TWO_SYSTEM_DEVICES.replacen("on_fault = \"off\"","on_fault = \"hold\"",1) }
                else { TWO_SYSTEM_DEVICES.to_owned() };
        let mut r=rig_devices(&cfg,ABORTING,&[("gasbox",TWO_SYSTEM_BEHAVIORS[2].1)],None);
        r.behavior_mode();
        r.start("chamber","open_and_wait");
        r.steps(100);
        let line=r.bus.signal("do.ch1").unwrap();
        println!("hold={hold} before {:?} {}",r.valve("chamber.v_rough"),r.snap.raw[line]);
        r.force("di.ch1",Some(0));
        r.steps(100);
        println!("after {:?} state={:?} {:?} raw={} abort_failure={:?}",r.owner("chamber").run,
            r.state("chamber"),r.valve("chamber.v_rough"),r.snap.raw[line],r.owner("chamber").abort_failure);
    }
}

#[test]
fn review_abort_boundary() {
    let cfg=TWO_SYSTEM_DEVICES.replacen("on_fault = \"off\"","on_fault = \"hold\"",1);
    let mut r=rig_devices(&cfg,ABORTING,&[("gasbox",TWO_SYSTEM_BEHAVIORS[2].1)],None);
    r.behavior_mode();
    r.start("chamber","open_and_wait");
    r.steps(100);
    r.force("di.ch1",Some(0));
    for _ in 0..100 {
        r.steps(1);
        if r.is_fault("chamber.v_rough") {break;}
    }
    let action=r.act("chamber",BehaviorAction::Abort);
    r.steps(100);
    let line=r.bus.signal("do.ch1").unwrap();
    println!("abort={action:?} end={:?} state={:?} valve={:?} raw={} cleanup={:?}",
        r.owner("chamber").run,r.state("chamber"),r.valve("chamber.v_rough"),
        r.snap.raw[line],r.owner("chamber").abort_failure);
    r.command(Command::AllOff);
    println!("after all off raw={}",r.snap.raw[line]);
}

#[test]
fn review_end_cycle() {
    for delay in [0,2,5,6] {
        let mut r=rig_with(r#"{"behaviors":[{"name":"short",
            "root":{"kind":"wait","ms":50},
            "on_abort":{"kind":"success"}}]}"#);
        r.behavior_mode();
        let action=|a|Command::Behavior{owner:r.owner_id("chamber"),
            behavior:r.behavior_id("chamber","short"),action:a,recipe:None};
        let (start,abort)=(action(BehaviorAction::Start),action(BehaviorAction::Abort));
        let mut outcomes=Vec::new();
        if delay==0 {
            r.task.step([Request::new(1,start),Request::new(2,abort)],
                CycleStats::default(),&mut r.snap,&mut outcomes);
        } else {
            r.command(start);
            r.steps(delay-1);
            r.task.step([Request::new(2,abort)],CycleStats::default(),&mut r.snap,&mut outcomes);
        }
        println!("delay={delay} {:?} {:?}",outcomes,r.owner("chamber").run);
    }
    for reverse in [false,true] {
        let mut r=aborting();
        r.start("chamber","open_and_wait");
        r.steps(100);
        let halt=Command::Behavior{owner:r.owner_id("chamber"),
            behavior:r.behavior_id("chamber","open_and_wait"),action:BehaviorAction::Halt,recipe:None};
        let mut cmds=[Request::new(1,halt),Request::new(2,Command::AllOff)];
        if reverse {cmds.reverse();}
        let mut out=Vec::new();
        r.task.step(cmds,CycleStats::default(),&mut r.snap,&mut out);
        println!("reverse={reverse} {:?} {:?} {:?} {}",out,r.owner("chamber").halted_by,
            r.owner("chamber").mode,r.snap.raw[r.bus.signal("do.ch1").unwrap()]);
    }
}
```

### crates/vc-gateway/tests/settings.rs

```rust
#[test]
fn review_settings_order() {
    for pause in [0,1,3] {
        let mut r=rig(&format!("order{pause}"),None,"");
        for threshold in [0.01,0.0001] {
            r.gateway.save_settings(&Session::login(Level::Engineer),None,"chamber",
                &[Some(threshold),None]).unwrap();
        }
        r.cycles(pause);
        let outcome=r.wait_base();
        println!("pause={pause} run={outcome:?} saved={:?}",r.file());
        for f in r.run_files() {println!("recorded threshold={}",f.header.settings[0].value);}
    }
}

#[test]
fn review_running_unpolled() {
    let mut r=rig("unpolled",None,"");
    let cmd=Command::Behavior{owner:r.chamber().1,behavior:BehaviorId(0),
        action:BehaviorAction::Start,recipe:None};
    r.gateway.submit(&Session::login(Level::Service),None,cmd).unwrap();
    r.core.exchange(|req,snap,mut out|r.task.step(req,CycleStats::default(),snap,&mut out));
    let result=r.gateway.save_settings(&Session::login(Level::Engineer),None,
        "chamber",&[Some(0.01),None]);
    r.core.loads(|load|{r.task.load(load);println!("task response {:?}",load.result);});
    r.cycles(60);
    println!("save={result:?} end={:?} saved={:?}",r.run(),r.file());
    println!("next={:?}",r.wait_base());
    for f in r.run_files(){println!("threshold={}",f.header.settings[0].value);}
}
```

### crates/vc-gateway/tests/recipes.rs

```rust
#[test]
fn review_pending_recipe() {
    for off in [false,true] {
        let mut r=rig(&format!("pending{off}"),&[("etch",ETCH)]);
        let seq=r.start_recipe(Level::Service,"etch").unwrap();
        let changed=parse_recipe(&ETCH.replace(r#""ar_flow": 40"#,r#""ar_flow": 60"#)).unwrap();
        r.gateway.edit_recipe(&as_level(Level::Process),None,save("etch",changed)).unwrap();
        r.gateway.session_changed(&Session::nobody(),"logout");
        if off {r.gateway.submit(&Session::nobody(),None,Command::AllOff).unwrap();}
        r.cycles(1);
        r.cycles(1);
        let mut seen=Vec::new();
        for _ in 0..3000 {
            if r.run()!=RunStatus::Running {break;}
            r.cycles(1);
            seen.push(r.mfc_setpoint());
        }
        println!("off={off} {:?} end={:?} 40={} 60={}",r.gateway.records().iter()
          .find(|x|x.seq==seq).unwrap().result,r.run(),seen.contains(&40.0),seen.contains(&60.0));
    }
}
```

### crates/vc-gateway/tests/behaviors.rs

```rust
#[test]
fn review_slot() {
    for tick in [false,true] {
        let mut r=rig(&format!("slot{tick}"),"");
        let idle=r#"{"behaviors":[{"name":"observe","root":{"kind":"success"}}]}"#;
        for def in [idle,ARGON_ONLY] {
            r.gateway.edit_behavior(&admin(),None,"gasbox",save(def)).unwrap();
            r.cycles(3);
        }
        r.behavior_mode();
        let start=r.start("gasbox","observe");
        r.gateway.submit(&admin(),None,start).unwrap();
        if tick {r.cycles(1);}
        r.gateway.edit_behavior(&admin(),None,"gasbox",Edit::Delete{name:"observe".into()}).unwrap();
        r.cycles(100);
        println!("tick={tick} {:?} valve={:?}",r.run("gasbox"),
                 r.gateway.snapshot().devices[r.device("gasbox.v_ar").index()]);
        for l in r.log() {
            if l["command"]=="behavior.start" || l["kind"]=="behavior" {println!("{l}");}
        }
    }
}
```
