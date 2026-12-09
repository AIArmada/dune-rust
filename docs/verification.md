# Verification and native route identity

Feature maps live in verify/feature-map/*.md with exactly these ordered H2 sections: Sub-features; How to get to it (user POV); Driving it with <Harness>; Gotchas. The third starts with Preconditions: followed by instructions. Run cargo dune verify:map.

The optional verify/harness.json contains schema 1 and a journeys map. Each journey declares launch, doctor, drive, evidence, cleanup (nonempty argv arrays), and nonempty artifact paths strictly under verify/evidence/<journey>/. Run cargo dune verify:run <journey> --dry-run to preview, then without --dry-run. Execute only trusted project code; Dune is not a sandbox. Cleanup runs after stage failure, and fresh nonempty evidence files must survive cleanup. Existing artifacts and symlinks are rejected, not silently removed.

For route identity, run cargo dune routes:snapshot target/routes-before.json --manifest-path <app/Cargo.toml>, repeat after conversion, and run cargo dune routes:compare target/routes-before.json target/routes-after.json --manifest-path <app/Cargo.toml>. Snapshot uses Laravel's native route:list --json -v, retains all returned metadata, and normalizes row order only. Choose the application manifest explicitly in multi-app workspaces. Evidence output paths are workspace-relative and never overwritten.
