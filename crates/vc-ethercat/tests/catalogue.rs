//! The catalogue files for the Goal 1 terminals describe the same layout
//! as the static definitions they will replace in Goal 2 step 2.5.

use vc_config::Catalogue;
use vc_ethercat::terminal::{self, Direction, Terminal};

fn assert_same(fixed: &Terminal) {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let ty = catalogue.get(fixed.name).expect("terminal in catalogue");
    assert_eq!(
        (ty.vendor_id, ty.product_code),
        (fixed.vendor_id, fixed.product_code),
        "{}",
        fixed.name
    );
    assert_eq!(ty.syncs.len(), fixed.syncs.len(), "{}", fixed.name);
    for (sm, fixed_sm) in ty.syncs.iter().zip(fixed.syncs) {
        let input = sm.direction == vc_config::Direction::Input;
        assert_eq!(input, fixed_sm.direction == Direction::Input);
        assert_eq!((sm.index, sm.watchdog), (fixed_sm.index, fixed_sm.watchdog));
        assert_eq!(sm.pdos.len(), fixed_sm.pdos.len());
        for (pdo, fixed_pdo) in sm.pdos.iter().zip(fixed_sm.pdos) {
            assert_eq!(pdo.index, fixed_pdo.index);
            let entries: Vec<_> = pdo
                .entries
                .iter()
                .map(|e| (e.index, e.subindex, e.bit_length))
                .collect();
            let fixed_entries: Vec<_> = fixed_pdo
                .entries
                .iter()
                .map(|e| (e.index, e.subindex, e.bit_length))
                .collect();
            assert_eq!(entries, fixed_entries, "PDO {:#06x}", pdo.index);
        }
    }
}

#[test]
fn goal_1_terminals_match_their_catalogue_files() {
    assert_same(&terminal::EK1100);
    assert_same(&terminal::EL1008);
    assert_same(&terminal::EL2008);
}
