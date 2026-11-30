# Customize Pinel colours

Create themes in `~/.config/pinel/themes/`, then select them in
**Settings → Theme**. You can change colours without rebuilding Pinel.
For fonts, layout, Lua commands and plugins, see the
[customization guide](CUSTOMIZATION.md).

## Start with an existing theme

Save this as `~/.config/pinel/themes/my-nord.lua`:

```lua
-- example: theme
return {
    name = "My Nord",
    extends = "Nord",
    ["accent.primary"] = "#88c0d0",
    ["sidebar.background"] = "#242933",
    ["syntax.comment"] = "#8190a5",
    ["editor.current_line"] = "#88c0d018",
}
```

Choose **My Nord** in Settings. Pinel checks theme files about once a second,
so saving the file updates the active theme and open editors. If a file fails
to run, the last working theme stays visible and an error names the file.
Fix the file and save again. Invalid individual colour entries are reported
and ignored; valid entries still apply.

The `name` is optional and defaults to the file stem. `extends` can name a
built-in theme or another user theme. Use unique names; a name already loaded
is skipped with a warning. Cycles, missing parents and inheritance chains
longer than eight steps produce warnings.

Built-ins: Pinel Blueberry Dark, Pinel Blueberry Light, Catppuccin Mocha,
Gruvbox Dark, GitHub Dark, Nord, TokyoNight and Ayu Dark.

## Palette slots and tokens

A palette supplies a complete starting theme. Tokens override individual
roles on top of it. Colours accept `#RRGGBB` or `#RRGGBBAA`.

| Palette slots | Role |
| --- | --- |
| `bg0`…`bg5` | Deep background through panels, editor, active rows, hover and pressed controls |
| `fg0`…`fg5` | Main text through progressively fainter text |
| `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `lavender` | Accent/status colours and default syntax groups |

For example, save this as `~/.config/pinel/themes/my-palette.lua`:

```lua
-- example: theme
local background = "#18202c"
return {
    name = "My Palette",
    bg2 = background,
    purple = "#a5b4fc",
    green = "#86efac",
    ["syntax.keyword"] = "#c4b5fd",
    ["editor.gutter.background"] = background,
}
```

Theme files run as real Lua 5.4 and must return a table with string keys and
values. Variables, string operations and arithmetic are available. Files,
programs, module loading and the `pinel` API are unavailable in theme files;
execution and memory are limited. Without `extends`, the initial palette is
Catppuccin Mocha.

When inheriting, palette slots are combined first and token overrides are
applied afterwards. An inherited token override takes precedence over a
palette slot; override that token explicitly if you want to replace it.

## Which token should I change?

Put the cursor on code and run **Developer: Inspect token under cursor** from
the command palette (`Cmd+Shift+P` on macOS, `Ctrl+Shift+P` elsewhere). The
notification shows the syntax scope stack, the matching `syntax.*` token and
its hex colour. This inspects text in the active editor; it does not inspect
hovered UI elements.

Common UI and editor tokens:

| Token | Role |
| --- | --- |
| `window.background`, `sidebar.background`, `editor.pane.background` | Main areas |
| `tab.active.background`, `tab.inactive.background`, `tabbar.background` | Tabs |
| `statusbar.background` | Status bar |
| `text.primary`, `text.secondary`, `text.muted`, `text.dim`, `text.placeholder` | UI text |
| `accent.primary`, `accent.foreground` | Main accent and text on it |
| `status.success`, `status.warning`, `status.error`, `status.info` | Status colours |
| `control.hover`, `control.pressed`, `border.subtle`, `border.faint` | Controls and borders |
| `editor.background`, `editor.text` | Canvas and fallback text |
| `editor.gutter.background`, `editor.gutter.border` | Gutter |
| `editor.line_number`, `editor.line_number.active` | Line numbers |
| `editor.current_line`, `editor.selection`, `editor.bracket_match` | Editing highlights |
| `editor.search_match`, `editor.search_match.current` | Search highlights |
| `editor.whitespace`, `editor.indent_guide` | Whitespace and indentation |
| `editor.scrollbar.background`, `editor.scroller` | Scrollbar track and thumb |

Syntax tokens: `syntax.comment`, `syntax.keyword`, `syntax.function`,
`syntax.type`, `syntax.string`, `syntax.number`, `syntax.constant`,
`syntax.variable`, `syntax.property`, `syntax.operator`, `syntax.punctuation`,
`syntax.foreground`, `syntax.background`, `syntax.caret`,
`syntax.line_highlight`.

Run **Generate Config Types** for the complete current token names and Lua
completion. Unknown names and malformed colours produce visible errors;
nearby names may be suggested.

## Use theme.lua or init.lua

`~/.config/pinel/theme.lua` uses the same table format and token names.
Choose **Custom (theme.lua)** to activate it. Its displayed name is always
Custom (theme.lua), even if the table contains a `name`.

For runtime overrides, put this in `~/.config/pinel/init.lua`:

```lua
-- example: init
pinel.opt.theme = "Nord"
pinel.theme.set_color("accent.primary", "#88c0d0")
pinel.theme.set_color("syntax.comment", "#8190a5")
```

Run **Reload Config** after editing `init.lua`. Live theme-file reload
rebuilds the selected file theme; use Reload Config to reapply runtime colour
overrides. Theme files and `set_color` use the same dotted token names.
Older names such as `base`, `mantle`, `mauve`, and `bg_primary` remain accepted
in their respective legacy paths; use palette slots and dotted tokens for
new configurations.

## Follow system light and dark mode

In **Settings → Theme**, enable **Match system appearance** and choose a light
and a dark theme. User themes can be selected too. The corresponding Lua
options are `follow_system_appearance`, `light_theme` and `dark_theme`.

## Import TextMate colours

Copy an XML `.tmTheme` file into `~/.config/pinel/themes/`. Its embedded name
(or file stem) appears in the theme picker. It can also be the parent of a Lua
theme through `extends`, and file changes participate in automatic reload.

Pinel imports foreground/background, common syntax scope colours, selection,
caret, line highlight, gutter, accent and search highlight when present. Panel
and muted text colours are derived from the imported foreground/background.
Common scopes map to Pinel's syntax tokens. Language-specific distinctions,
per-scope backgrounds and original font styles are not reproduced. VS Code
JSON themes are not currently imported.

## For contributors

- [Token registry, palette and scope rules](../src/theme.rs)
- [Bundled theme files](../src/themes/)
- [Discovery, inheritance and reload fingerprints](../src/config/theme_manager.rs)
- [TextMate importer](../src/config/theme_import.rs)
- [Editor setup and applying themes to open tabs](../src/app.rs)
- [Canvas style fields](../crates/iced-code-editor/src/theme.rs)
- [Highlighting engine decision](HIGHLIGHTING_DECISION.md)

Run `cargo test` and `cargo clippy -- -D warnings` after code changes. The
inspector tests compare its reported colours with syntect highlighting across
all built-in themes.
