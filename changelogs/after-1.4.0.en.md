# Unreleased changes since Eidos 1.4.0

The self-hosted compiler can now [create applications and libraries](../docs/en/projects.md#create-a-project) with `eidosc new PATH` and `eidosc new PATH --lib`. Both templates include a manifest and an empty lock file for immediate offline checks with `--locked`.

Use [`eidosc init`](../docs/en/projects.md#initialize-an-existing-directory) in an existing directory. Select a source explicitly with `--entry hello.eidos` or let the compiler find a unique conventional entry. Both commands accept `--name` and refuse to overwrite a project.
