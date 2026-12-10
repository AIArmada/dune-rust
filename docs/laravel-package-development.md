# Laravel Rust package development

Use native Cargo crates and native Laravel Rust providers. A reusable package may depend on other reusable packages and expose actual public Rust types; it must not depend on a host application. No Dune runtime provider or package dependency is necessary.

Declare schema 2 role package, focused resource ownership or modular features. The Cargo workspace supplies package identity and resolution. For independent hosts, declare deployment domains by exact workspace-relative member directories, including reusable packages in each domain where deployed.

Run the development CLI from the workspace. Keep provider registration, migrations, config, native model behavior, tests and production build under consumer control.
