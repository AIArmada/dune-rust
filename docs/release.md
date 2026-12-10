# Release and installation

The package declares Rust 1.99 as its minimum supported toolchain. Linux x86_64 is the first CI-verified host. Release readiness additionally runs native toolchain, lint, tests, consumer check/tests and local CLI installation on macOS and Windows. These hosts are not claimed as verified until their exact-head jobs pass; cross-compilation targets are not certified. Native PostgreSQL/Redis service integration remains on Linux. The Release readiness workflow exercises the declared minimum and current stable toolchains independently, creates the Cargo archive, records its SHA-256, extracts it, and installs the CLI from the archive with its included lockfile. No registry publication is authorized by the workflow.

For a reproducible development install from an approved Git revision:

    cargo install --locked --git https://github.com/AIArmada/dune-rust --rev <approved-commit> aiarmada-dune

For a checked-out approved revision:

    cargo install --locked --path .

The native provider is only for a development/test host. The CLI is the recommended standalone adoption path. Do not add the provider or Dune package to the production dependency graph. The billing application fixture uses a real optional provider feature; release readiness checks default, no-default and all-feature production builds, resolved normal/build dependency graphs, and the feature-dependent native routes. These checks demonstrate the supported fixture, not every possible consumer binary.

Before any publication, require the entire acceptance ledger and exact-head checks, review the archive contents and license, approve the version and release notes, and explicitly authorize a registry release. Keep publish = false until that decision. No secrets or publishing token is required by release readiness.
