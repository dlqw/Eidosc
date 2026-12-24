# Contributing to Eidos

You can [report an issue](https://github.com/dlqw/Eidosc/issues) with the
output of `eidosc --version`, your operating system, the command you ran,
and a small example that shows the problem. Include what you expected and
what you observed. For security reports, see the [security policy](SECURITY.md).

## Try a change

The [compiler guide](docs/en/compiler.md) explains how to install the SDK
and rebuild the compiler. From the repository root, you can check and run
the [inventory example](examples/inventory) with your chosen compiler.

```sh
eidosc check examples/inventory --offline
eidosc interpret examples/inventory --offline
```

When you open a pull request, describe the user-visible change and how
others can reproduce it. For a documentation fix, link to the affected
page and include the corrected example or wording.
