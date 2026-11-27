# Luma Language Support for VS Code

This source extension provides `.luma` syntax highlighting, comment toggling,
automatic quote/parenthesis pairing, and indentation for Luma blocks. It does
not provide a language server, completion, or diagnostics.

## Install from this repository

From this directory, package the extension and install the generated VSIX:

```sh
npx --yes @vscode/vsce package
code --install-extension ./luma-language-0.1.0.vsix
```

Restart or reload VS Code, then open a `.luma` file. To uninstall it, use the
Extensions view in VS Code or run:

```sh
code --uninstall-extension sschuman.luma-language
```

The extension is not yet published to the Visual Studio Marketplace.
