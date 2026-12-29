//! Test-only feasibility oracle. It intentionally does not implement product I/O.
//! Native cases are ignored until explicitly selected in an owned hosted Windows runner.
#[cfg(all(test, windows))]
mod native;

#[cfg(test)]
mod reference_model {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Exit {
        RejectedBeforeRename,
        Confirmed,
        Indeterminate,
    }
    #[derive(Clone, Copy, Debug)]
    struct Inputs {
        explicit_save: bool,
        same_owner: bool,
        same_draft: bool,
        same_lock: bool,
        same_stage: bool,
        same_root: bool,
        fresh_proof: bool,
        exact_prior: bool,
        native_success: bool,
        post_proof: bool,
        final_identity: bool,
        final_bytes: bool,
    }
    // Reference acceptance, not production code. A possible rename is never reclassified
    // as pre-rename cancellation allowing cleanup/retry.
    fn oracle(i: Inputs) -> Exit {
        if !(i.explicit_save
            && i.same_owner
            && i.same_draft
            && i.same_lock
            && i.same_stage
            && i.same_root
            && i.fresh_proof
            && i.exact_prior)
        {
            return Exit::RejectedBeforeRename;
        }
        if i.native_success && i.post_proof && i.final_identity && i.final_bytes {
            Exit::Confirmed
        } else {
            Exit::Indeterminate
        }
    }
    #[test]
    fn all_4096_combinations_never_confirm_stale_or_partial_publication() {
        let mut counts = [0; 3];
        for n in 0u16..4096 {
            let b = |bit: u32| n & (1 << bit) != 0;
            let i = Inputs {
                explicit_save: b(0),
                same_owner: b(1),
                same_draft: b(2),
                same_lock: b(3),
                same_stage: b(4),
                same_root: b(5),
                fresh_proof: b(6),
                exact_prior: b(7),
                native_success: b(8),
                post_proof: b(9),
                final_identity: b(10),
                final_bytes: b(11),
            };
            let result = oracle(i);
            if n & 255 != 255 {
                assert_eq!(result, Exit::RejectedBeforeRename);
                counts[0] += 1;
            } else if n == 4095 {
                assert_eq!(result, Exit::Confirmed);
                counts[1] += 1;
            } else {
                assert_eq!(result, Exit::Indeterminate);
                counts[2] += 1;
            }
        }
        assert_eq!(counts, [4080, 1, 15]);
    }
    #[test]
    fn exact_prior_distinguishes_absent_from_empty_and_changes() {
        let old = b"fixture:opaque-sealed-prior".as_slice();
        let values = [
            None,
            Some(b"".as_slice()),
            Some(old),
            Some(b"changed".as_slice()),
        ];
        for (a, prior) in values.iter().enumerate() {
            for (b, observed) in values.iter().enumerate() {
                assert_eq!(prior == observed, a == b);
            }
        }
    }
}
