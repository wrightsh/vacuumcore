# Phase F evidence and reproduction

[R23](R23.md) · [R24](R24.md) · [R25](R25.md) · [R26](R26.md) · [R27](R27.md)

Codex, 2027-01-01 UTC. HEAD 54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac. No tracked differences. Existing untracked review directory excluded. Linux, Intel i5-10505, rustc 1.101.0, default features, local dependency cache offline. Use a fresh git archive of this revision with disposable HOME and TMPDIR, keeping toolchain and Cargo cache available. Use separate copies for probes. No production data, bus access, target installation, GUI, remote CI, macOS, or approval execution. Earlier CI and trials evidence in [R01](R01.md) and [Phase E](phase-e-checks.md).

## Baseline controls

In the Git checkout, run `python3 docs/review/reviews/phase-f-scan.py` for the [text inventory](phase-f-scan.csv). Parsed all tracked Cargo.toml with Python tomllib. All 21 member packages inherit version, edition, rust-version and lints. Both apps, vc-ethercat, vc-host and vc-igh-sys declare igh. No /home/, /Users/ or /tmp/ text hits in tracked device and tool Markdown. This narrow check cannot exclude all environment-dependent output.

Run the following in the disposable source root. Elapsed times reported by Cargo on this machine include differing cache states.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build -j4 --locked -p xtask
target/debug/xtask device-docs --check
target/debug/xtask device-docs --check
cargo test -j4 --locked -p vc-gateway -p vc-host
```

Build 19.52 s, both checks returned zero with nothing to change. Test compilation 7.63 s. 270 passed, zero failed or ignored. Includes synthetic tests for account replacement, file ownership, idle settings, policy, logging and recorder recovery. Existing tests verify new logins. F053 and F054 are source conclusions, with runtime station evidence outstanding.

## Capacity controls

```sh
cargo build --release --locked -j4 -p vc-rt -p vc-sim --example sim_cost --example soak --example port_cost
for args in '1 1' '1 8' '4 1' '4 8'
do
    target/release/examples/port_cost $args 0
done
target/release/examples/soak --seconds 0
target/release/examples/soak --seconds 60
cargo run --release --locked -j4 -p vc-trials --example trials_cost -- 4 5
```

First release build 39.17 s. Trial example compilation 21.34 s. Soak used ordinary scheduling, both returned zero. The empty interval is a negative control, subject to thread scheduling. The measured 60 s includes unrelated machine activity. See R25 for all limits and values.

### One-factor simulation driver

Run the Python below at the disposable source root. It creates a temporary example and three local input files. Median and slowest are reported by sim_cost. Each process reports Linux ru_maxrss in KiB. The last child is expected to reject the oversized tree. For the original signal-count control use an empty bus-extra and zero additional gauges. An initial shared-channel attempt failed device validation. The final sweep uses distinct channels.


```python
from pathlib import Path
import subprocess,os,resource,json
base=Path("crates/vc-rt/examples/sim_cost.rs").read_text()
s=base.replace('let devices = resolve_devices','let text = std::fs::read_to_string("extra.toml")?; let devices = resolve_devices').replace('"devices.toml", devices,','"devices.toml", &format!("{devices}\\n{text}"),').replace('let sources:', 'let edited=std::fs::read_to_string("edited.json")?; let sources:').replace('            text,','            text: if *owner=="chamber"{&edited}else{text},')
s=s.replace('let mut snapshot =','let (mut reader,mut core)=vc_api::local::link(describe_tool(&bus,&devices,&behaviors),64); task.set_rows(core.take_rows().unwrap()); let mut snapshot =')
s=s.replace('times.push(start.elapsed().as_secs_f64());','times.push(start.elapsed().as_secs_f64()); println!("rows {}",reader.rows().count());' ,1)
s=s.replace('let bus = resolve("bus.toml", bus,','let expanded=format!("{bus}{}",std::fs::read_to_string("bus-extra")?); let bus = resolve("bus.toml", &expanded,')
Path('bus-extra').write_text(''.join(f'\n[[slave]]\nposition = {15+i}\ntype = "EL3062"\nname = "spare{i}"\n' for i in range(32)))
Path("crates/vc-rt/examples/scale.rs").write_text(s)
subprocess.run('cargo build --release --locked -p vc-rt --example scale'.split(),check=True)
for gauges,nodes,period,minutes in [(0,0,100,1),(16,0,100,1),(64,0,100,1),(0,16,100,1),(0,64,100,1),(0,0,10,1),(0,0,1000,1),(0,0,100,10),(0,0,100,60),(0,128,100,1)]:
 print((gauges,nodes,period,minutes),flush=True)
 g=Path("tools/rie/devices.toml").read_text().split("[[device]]")
 gauge=next(v for v in g if 'name = "g_chamber"' in v)
 Path("extra.toml").write_text(''.join('[[device]]'+gauge.replace('g_chamber',f'copy{i}').replace('ai.ch1.value',f'spare{i//2}.ch{1+i%2}.value') for i in range(gauges)))
 tree=json.loads(Path("tools/rie/behaviors/chamber.json").read_text())
 b=next(v for v in tree['behaviors'] if v['name']=='pump_down')
 b['log']['period_ms']=period
 b['root']['children'][:0]=[dict(kind='wait',title='Extra',ms=10)]*nodes
 Path('edited.json').write_text(json.dumps(tree))
 p=subprocess.Popen(['target/release/examples/scale',str(minutes)])
 print(os.wait4(p.pid,0)[1:],flush=True)

```
## Recorder and parser probes

In a disposable copy insert the first fragment just inside the closing brace of the final tests module in crates/vc-gateway/src/recorder.rs and the second in run_file.rs. Use an empty disposable temporary directory. These are observations of the baseline, including the defect. The early-row test operates at the recorder boundary. It does not establish the likelihood of such delay during production.


```rust
    #[test]
    fn review_early() {
        for n in [16384,16385] {
            let dir=dir("review-early");
            let recorder=Recorder::start(&dir).unwrap();
            let link=recorder.link().unwrap();
            for i in 0..n { if i%128==0 { link.send(Msg::Rows(rows(1,i,(n-i).min(128)))); } }
            link.send(Msg::Open(Box::new(opening(1))));
            link.send(Msg::End(Box::new(end(1))));
            recorder.close();
            let data=files(&dir);
            let file=&data[0];
            let footer=file.footer.as_ref().unwrap();
            println!("{n} {} {} {} {}", file.rows.len(),file.rows[0].t_ms,footer.rows,footer.lost_rows);
            assert_eq!((file.rows.len(),footer.rows,footer.lost_rows),(16384,16384,0));
            assert_eq!(file.rows[0].t_ms,(n-16384)*100);
        }
    }

```

```rust
    #[test]
    fn review_read() {
        let n=std::env::var("N").unwrap().parse::<u32>().unwrap();
        let mut data=header_bytes(&header(30));
        for i in 0..n {push_row(&mut data,&row(10*i,&[1.;30]));}
        let now=std::time::Instant::now();
        let decoded=parse(&data).unwrap();
        println!("{} rows {} bytes {:?}",decoded.rows.len(),data.len(),now.elapsed());
        assert_eq!(decoded.rows.len(),n as usize);
    }

```

Run `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo test --locked -j3 -p vc-gateway --lib review_early -- --nocapture`. The control and overflow lines were `16384 16384 0 16384 0` and `16385 16384 100 16384 0` (sent, decoded, first ms, footer rows, footer loss).

Run the emitted unit-test executable directly with arguments `review_read --nocapture` and N set in the environment. Measure each child separately with os.wait4. No disk read in timed region. The synthetic file is deliberately open, with no footer.

| Rows | Bytes | Parse ms in three processes | Peak RSS KiB respectively |
|---:|---:|---|---|
| 6,000 | 794,930 | 6.972, 6.569, 8.059 | 11232, 11360, 11360 |
| 60,000 | 7,922,930 | 68.878, 73.845, 69.632 | 21940, 22000, 21792 |
| 360,000 | 47,522,930 | 449.177, 449.338, 449.211 | 109696, 109796, 109928 |

## Offline rollback exercise

Use the disposable checkout with xtask built above. Only run with fresh stations and evidence directories. These are local copies, no active applications. The expected difference is the opening timeout row only. All comparisons after reversal exited zero.

```sh
set -eu
mkdir -p stations/A stations/B evidence
cp -R tools/rie stations/A/current
cp -R tools/rie stations/A/next
cp -R tools/rie stations/B/current
cp -R tools/evaporator stations/B/other
sheet() { target/debug/xtask device-docs --tool "$1" --out "evidence/$2.md"; }
sheet stations/A/current a0
sheet stations/B/current b0
sheet stations/B/other e0
sed -i '0,/open_timeout_ms = 2000/s//open_timeout_ms = 2100/' stations/A/next/devices.toml
mv stations/A/current stations/A/old
mv stations/A/next stations/A/current
sheet stations/A/current a1
sheet stations/B/current b1
diff -u evidence/a0.md evidence/a1.md || test $? = 1
mv stations/A/current stations/A/candidate
mv stations/A/old stations/A/current
sheet stations/A/current a2
sheet stations/B/current b2
sheet stations/B/other e2
cmp evidence/a0.md evidence/a2.md
cmp evidence/b0.md evidence/b1.md
cmp evidence/b0.md evidence/b2.md
cmp evidence/e0.md evidence/e2.md
diff -qr tools/rie stations/A/current
diff -qr tools/rie stations/B/current
diff -qr tools/evaporator stations/B/other

```

## Recorder integration control

In the same disposable workspace run `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked -j4 -p vc-gateway --example record_checks -- "$TMPDIR/flow" 6` with a new output path. The probe additions above are test-only. The example moves dates and writes synthetic history. All six simulated flow checks reported Succeeded. Files totalled 437,250 bytes plus 25,018 bytes for the monthly index on the review date. Month boundaries and generated results affect totals. No window, physical flow or durability claim.
