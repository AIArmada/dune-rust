# Rules and remediation

Run cargo dune rules and cargo dune inventory table:<name> before editing. Fix ownership at its source, not by duplicating a resource or weakening the rules. Use native Rust module visibility, narrow contracts and explicit collaborators. Keep business transactions in owning actions. Never add allow, expect, ignore, legacy branches or a production Dune dependency. Report reproducible false positives with positive, negative and bypass fixtures. Inspect the actual proof boundaries in Dune documentation.
