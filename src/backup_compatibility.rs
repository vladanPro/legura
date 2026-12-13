//! Explicit reader policy for backup producer versions, separate from container format.

pub fn reader_accepts_producer(reader: &str, producer: &str) -> bool {
    reader == producer
        || matches!(
            (reader, producer),
            ("0.0.2", "0.0.1")
                | ("0.0.3", "0.0.1" | "0.0.2")
                | ("0.0.4", "0.0.1" | "0.0.2" | "0.0.3")
                | ("0.0.5", "0.0.1" | "0.0.2" | "0.0.3" | "0.0.4")
                | ("0.0.6", "0.0.1" | "0.0.2" | "0.0.3" | "0.0.4" | "0.0.5")
                | (
                    "0.0.7",
                    "0.0.1" | "0.0.2" | "0.0.3" | "0.0.4" | "0.0.5" | "0.0.6"
                )
                | (
                    "0.0.8",
                    "0.0.1" | "0.0.2" | "0.0.3" | "0.0.4" | "0.0.5" | "0.0.6" | "0.0.7"
                )
                | (
                    "0.0.9",
                    "0.0.1" | "0.0.2" | "0.0.3" | "0.0.4" | "0.0.5" | "0.0.6" | "0.0.7" | "0.0.8"
                )
                | (
                    "0.0.10",
                    "0.0.1"
                        | "0.0.2"
                        | "0.0.3"
                        | "0.0.4"
                        | "0.0.5"
                        | "0.0.6"
                        | "0.0.7"
                        | "0.0.8"
                        | "0.0.9"
                )
        )
        || (reader == "0.0.11"
            && matches!(
                producer,
                "0.0.1"
                    | "0.0.2"
                    | "0.0.3"
                    | "0.0.4"
                    | "0.0.5"
                    | "0.0.6"
                    | "0.0.7"
                    | "0.0.8"
                    | "0.0.9"
                    | "0.0.10"
            ))
}

pub fn current_reader_accepts(producer: &str) -> bool {
    reader_accepts_producer(env!("CARGO_PKG_VERSION"), producer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_forward_compatibility_is_allowed() {
        assert!(reader_accepts_producer("0.0.1", "0.0.1"));
        assert!(reader_accepts_producer("0.0.2", "0.0.1"));
        assert!(reader_accepts_producer("0.0.2", "0.0.2"));
        assert!(!reader_accepts_producer("0.0.1", "0.0.2"));
        assert!(!reader_accepts_producer("0.0.2", "0.0.0"));
        assert!(!reader_accepts_producer("0.0.2", "0.0.3"));
        assert!(reader_accepts_producer("0.0.3", "0.0.1"));
        assert!(reader_accepts_producer("0.0.3", "0.0.2"));
        assert!(reader_accepts_producer("0.0.3", "0.0.3"));
        assert!(!reader_accepts_producer("0.0.3", "0.0.4"));
        assert!(!reader_accepts_producer("0.0.3", "0.0.0"));
        assert!(!reader_accepts_producer("0.0.3", "0.0.2-dev"));
        assert!(!reader_accepts_producer("0.0.2", "0.0.1-dev"));
    }

    #[test]
    fn categories_release_accepts_only_known_historical_producers() {
        for producer in ["0.0.1", "0.0.2", "0.0.3", "0.0.4"] {
            assert!(reader_accepts_producer("0.0.4", producer));
        }
        for producer in ["0.0.0", "0.0.5", "0.0.4-dev", "0.0.3-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.4", producer));
        }
        assert!(!reader_accepts_producer("0.0.3", "0.0.4"));
    }

    #[test]
    fn themes_release_keeps_known_backups_readable_without_enabling_downgrade() {
        for producer in ["0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5"] {
            assert!(reader_accepts_producer("0.0.5", producer));
        }
        for producer in ["0.0.0", "0.0.6", "0.0.5-dev", "0.0.4-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.5", producer));
        }
        assert!(!reader_accepts_producer("0.0.4", "0.0.5"));
    }

    #[test]
    fn seo_release_accepts_known_backups_without_enabling_downgrade() {
        for producer in ["0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6"] {
            assert!(reader_accepts_producer("0.0.6", producer));
        }
        for producer in ["0.0.0", "0.0.7", "0.0.5-dev", "0.0.6-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.6", producer));
        }
        assert!(!reader_accepts_producer("0.0.5", "0.0.6"));
    }

    #[test]
    fn starter_release_accepts_known_backups_without_enabling_downgrade() {
        for producer in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7",
        ] {
            assert!(reader_accepts_producer("0.0.7", producer));
        }
        for producer in ["0.0.0", "0.0.8", "0.0.6-pilot.2", ""] {
            assert!(!reader_accepts_producer("0.0.7", producer));
        }
        assert!(!reader_accepts_producer("0.0.6", "0.0.7"));
    }

    #[test]
    fn customize_release_reads_known_backups_without_enabling_downgrade() {
        for producer in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8",
        ] {
            assert!(reader_accepts_producer("0.0.8", producer));
        }
        for producer in ["0.0.0", "0.0.9", "0.0.7-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.8", producer));
        }
        assert!(!reader_accepts_producer("0.0.7", "0.0.8"));
    }

    #[test]
    fn bricktory_release_reads_known_backups_without_enabling_downgrade() {
        for producer in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8", "0.0.9",
        ] {
            assert!(reader_accepts_producer("0.0.9", producer));
        }
        for producer in ["0.0.0", "0.0.10", "0.0.8-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.9", producer));
        }
        assert!(!reader_accepts_producer("0.0.8", "0.0.9"));
    }

    #[test]
    fn plugins_release_accepts_known_backups_but_not_future_or_prerelease_producers() {
        for producer in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8", "0.0.9",
            "0.0.10",
        ] {
            assert!(reader_accepts_producer("0.0.10", producer), "{producer}");
        }
        for producer in ["0.0.0", "0.0.11", "0.0.10-dev", "0.0.9-pilot.1", ""] {
            assert!(!reader_accepts_producer("0.0.10", producer), "{producer}");
        }
        for reader in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8", "0.0.9",
        ] {
            assert!(!reader_accepts_producer(reader, "0.0.10"), "{reader}");
        }
    }

    #[test]
    fn spark_reader_accepts_known_history_but_old_readers_reject_new_backups() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.0.11");
        for producer in [
            "0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8", "0.0.9",
            "0.0.10", "0.0.11",
        ] {
            assert!(current_reader_accepts(producer));
        }
        for producer in ["0.0.0", "0.0.12", "0.0.11-dev", "0.0.10-pilot.1", ""] {
            assert!(!current_reader_accepts(producer));
        }
        assert!(!reader_accepts_producer("0.0.10", "0.0.11"));
    }
}
