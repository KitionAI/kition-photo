<div align="center">

# Kition Photo

**Kition Photo: a layered image editor that opens .psd files, for people and AI agents**

Layers and blend modes · Adjustment layers · Masks · Type, CJK included · Layer styles · MCP tools for agents

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-5645d4)](LICENSE)
[![npm: @kition/sdk](https://img.shields.io/npm/v/@kition/sdk?label=%40kition%2Fsdk&color=5645d4)](https://www.npmjs.com/package/@kition/sdk)
[![KHP 202612](https://img.shields.io/badge/KHP-202612-5645d4)](https://github.com/kitharness/kitharness)
[![Engine: Rust](https://img.shields.io/badge/engine-Rust%20%2B%20WebAssembly-5645d4)](bindings/wasm)

[Use it in Kition](https://kition.ai) · [Embed it](#embed-it-in-your-app) · [Give it to your agent](#give-it-to-your-agent) · [Showcase](https://github.com/KitionAI/kition-showcase/tree/main/photo) · [Developer docs](https://developer.kition.ai) · [KHP](https://github.com/kitharness/kitharness)

</div>

A layered image tends to stay locked in the app that made it. Open a `.psd` anywhere else and you
often get a flat picture: the type is pixels, the adjustments are baked in, the layers are gone.
An AI agent asked to change one word on a poster has the same problem. It sees pixels, not the
text layer.

Photo opens the `.psd` itself and keeps it layered. You work in an editor with a toolbox,
an options bar and Layers, Properties and Adjustments panels, and save back to `.psd`. An AI agent
works on the same file through the same engine: it reads the layer stack, changes a layer by its
name, and checks the result before it hands the file back to you.

<img src="assets/readme/hero.png" alt="The Photo editor on an autumn sale poster: a gradient background, a cream card with its type, a red star badge, and its type and shape layers in the Layers panel." width="100%" />

## What it does

### Why Photo

- **Your `.psd` stays layered.** Layers, groups, blend modes, opacity, layer masks, clipping masks,
  type, object layers and solid color fill layers survive saving to `.psd` and opening again.
- **Adjust without touching pixels.** Levels and Hue/Saturation are adjustment layers: change
  them, hide them or delete them later, and the layers below stay as they were.
- **Type that stays text.** Point text, Chinese, Japanese and Korean included, stays an editable
  type layer, with Drop Shadow and Stroke styles that are saved with it.
- **Built for agents.** An agent inspects the layer stack, runs the editor's own commands on a
  layer by name or id, and checks the file for problems. It can work in a draft that you review.
- **Embeds in any web page.** The editor runs in a sandboxed frame on your own origin, over your
  storage and your users. No Kition server in the loop.
- **Open source.** Apache-2.0, engine and editor. The engine is Rust, compiled to WebAssembly, so
  the same code draws the editor and serves agents.

### See it

<table>
<tr>
<td width="50%"><img src="assets/readme/see-1.png" alt="The Layers panel with the badge layer selected and its context menu open: blending options, duplicate, group, masks and layer styles." /><br /><b>Layers</b>: blend modes, opacity, groups, masks and styles on every layer; right-click a layer for what you can do with it.</td>
<td width="50%"><img src="assets/readme/see-2.png" alt="A Hue/Saturation adjustment layer on top of the poster turns its colors teal, with its Hue setting at 150 degrees in Properties." /><br /><b>Adjustment layers</b>: recolor the whole poster with one layer you can change or hide later.</td>
</tr>
<tr>
<td width="50%"><img src="assets/readme/see-3.png" alt="An elliptical selection on the star badge made into a layer mask: the badge is cut to a circle and the mask shows beside the layer." /><br /><b>Masks from selections</b>: draw a selection, add a mask, and the hidden pixels stay on the layer.</td>
<td width="50%"><img src="assets/readme/see-4.png" alt="The Fall Sale headline with a new drop shadow, its font and size in the Character panel, and Drop Shadow listed under the layer." /><br /><b>Type and layer styles</b>: the headline stays text, with a drop shadow added from the Layers panel.</td>
</tr>
</table>

### Made with Photo

<table>
<tr>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/photo/neon-noodle-bar-sign"><img src="assets/readme/made-1.png" alt="A glowing neon noodle bar sign on a dark brick wall, made of type and stroked shapes." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/photo/cinematic-color-grade"><img src="assets/readme/made-2.png" alt="A dusk seascape with a lighthouse, graded teal and orange with a stack of adjustment layers." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/photo/isometric-city-block"><img src="assets/readme/made-3.png" alt="A small isometric town of towers, a cafe, trees and a road, every face a flat-shaded shape." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/photo/magazine-feature-spread"><img src="assets/readme/made-4.png" alt="A travel magazine spread with an illustrated opener, a serif headline and two columns of text." /></a></td>
</tr>
</table>

Every sample is built with Photo's own commands. [See all of them](https://github.com/KitionAI/kition-showcase/tree/main/photo).

### Formats

| Opens | Creates | Exports |
| --- | --- | --- |
| `.psd`, `.psb`, `.kphoto` | `.psd`, `.kphoto` | `.png`, `.jpg`, `.tiff`, `.webp`, `.mp4` |

## Quick start

### Use it in Kition

Open a `.psd`, `.psb` or `.kphoto` file in Kition and it opens in this editor. Kition's agent
works on the same file while you do. [Download Kition](https://github.com/KitionAI/kition/releases/latest).

### Embed it in your app

Photo's editor is a static package you host yourself, mounted into your page with the Kition
SDK's [`@kition/sdk/embed`](https://www.npmjs.com/package/@kition/sdk). You keep the files and the
users; the editor reads and writes through the functions you give it.

1. Get the editor package from npm, `@kition/photo` (`npm pack @kition/photo`),
   and serve the `photo-ui/` folder inside it as static files on its own origin, with the headers in the
   [embed reference](https://github.com/KitionAI/kition-sdk/blob/main/docs/platform/reference/embed.md).
2. Install the SDK and mount the editor:

```sh
npm install @kition/sdk
```

```ts
import { KitionEmbed } from '@kition/sdk/embed'

const editor = await KitionEmbed.mount(document.getElementById('photo')!, {
  kit: { id: 'kit.photo', url: 'https://kits.example.com/photo-ui/' }, // the package you host
  file: { id: 'autumn-sale', name: 'Autumn sale.psd' },
  storage: {
    read: async (id) => api.read(id),                    // { bytes, version }
    write: async (id, bytes, { expectedVersion }) =>     // refuse a stale version
      api.write(id, bytes, expectedVersion),             // { version }
  },
})
```

Every save carries the version it read, so an edit made elsewhere is never written over. The
[embed guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/embed.md) covers identity,
co-editing and an agent working inside the open editor.

### Give it to your agent

The engine also runs headless, and `kition`, the Kition SDK's command line, serves it as MCP tools
(`photo_inspect`, `photo_run`, `photo_check`, ...) on a folder of images, for any MCP client.
Nothing is compiled: you need neither Rust nor the Kition app. Install `kition`, then connect your
agent in the folder:

```sh
npm install -g @kition/cli        # Node.js 20 or later; gives the kition command
kition agent add claude           # or codex, cursor: registers kition's MCP server
```

Without installing it:
`claude mcp add kition -- npx -y @kition/cli mcp --workspace "$PWD"`. Without Node.js, install
`kition` with `curl -fsSL https://github.com/KitionPkg/kition-base/releases/latest/download/install.sh | sh`
(Windows: `irm https://github.com/KitionPkg/kition-base/releases/latest/download/install.ps1 | iex`)
and run the same `kition agent add`.

`kition` holds no kit. The first time the agent opens a `.psd` or `.kphoto` file, through the
`kit_inspect` tool the server offers until Photo is installed, `kition` downloads Photo's headless
executable into `~/.kition/kits` and the photo tools appear. `kition kit install photo` downloads it
ahead of time, and `kition kit upgrade` moves it to the newest version. Claude Desktop, Cursor,
Codex and the other commands are in the SDK's
[agent guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/agent.md#connect-your-agent)
and [`kition` guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md). To run a
build of your own (working on the kit itself), see
[docs/development.md](docs/development.md#build-and-test).

A real session on a copy of the showcase poster, abridged:

```text
> photo_inspect {"path":"poster.psd","preview":false}
Opened `poster.psd`: 1200 x 800 px, Rgb, 8-bit, 9 layers
  layer:5 Discount  text   "-30%"
  layer:4 Badge     shape  effects: stroke, 6 px outside, #FFFAF2
  layer:3 Card      shape  effects: dropShadow
  …
  revision hvz0

> photo_run {"path":"poster.psd","basis":"hvz0","steps":[
    {"command":"text.edit","params":{"id":"layer:5","text":"-40%"}},
    {"command":"layer.setStyle","params":{"id":"layer:4","effects":[
      {"kind":"stroke","width":6,"position":"outside","paint":{"kind":"color","rgb":"#FFFAF2"}},
      {"kind":"colorOverlay","color":{"rgb":"#2E7D5B"}}]}}]}
Ran 2 commands on `poster.psd` (saved): 1200 x 800 px, Rgb, 8-bit, 9 layers Changes: objects 2 changed.

> photo_inspect {"path":"poster.psd","preview":false}
  layer:5 Discount  text   "-40%"
  layer:4 Badge     shape  effects: stroke, 6 px outside, #FFFAF2; colorOverlay #2E7D5B
  …

> photo_check {"path":"poster.psd"}
Checked `poster.psd`: no errors, 1 warning, 1 note.
  photo.text-low-contrast (warning) layer:7: Type layer "Subtitle" has local contrast of 4.4:1
  against its backdrop (target 4.5:1). […]
  photo.font-substituted (info) layer:6: Type layer "Headline" asks for Inter at weight 700, which
  no font here has, so it is drawn at weight 600. […]
```

The layer lines and the check's lines are trimmed from the JSON the tools answer. The agent wrote
the badge's effects back as it had read them, with a Color Overlay added. The warning was there
before the edit. The note is there in the editor too: the kit's Inter has the weights 400, 500 and 600
([docs/development.md](docs/development.md#fonts)).
The agent's guide is [agent/guide.md](agent/guide.md).

## Maturity

Version 0.2.2026122821 · KHP 202612, conformance level `agent-ready`.

| Works today | Partly there | Not yet |
| --- | --- | --- |
| Layers, groups, blend modes and opacity, saved to `.psd`<br />Levels and Hue/Saturation adjustment layers<br />Layer masks from selections, and clipping masks<br />Type, CJK included, with Drop Shadow and Stroke styles<br />Object layers and their contents | Filters: blur, noise, distort, stylize<br />Making, saving and loading selections<br />Free Transform and warps<br />Paths and shapes<br />Color profiles and image modes | A full color picker dialog<br />The Raw Develop dialog<br />Printing from the editor<br />Preferences dialogs |

Known gaps: [docs/gaps.md](docs/gaps.md). What's next: [docs/roadmap.md](docs/roadmap.md).

## Build and contribute

Build and test instructions are in [docs/development.md](docs/development.md). Read
[CONTRIBUTING.md](.github/CONTRIBUTING.md) before opening a pull request, and ask questions in
[Discussions](https://github.com/KitionAI/kition/discussions) or on [Discord](https://discord.gg/xKu4UZp3q8).

<!-- kition-family:begin (generated by kition-base from templates/community/repositories.json, its family; edit the data there, not this text) -->
## The Kition family

Kition is the open pro suite for AI: 16 kits, editors that people and AI agents use on the same files, and the products around them ([all repositories](https://github.com/KitionAI)).

| Product | What it is | Links |
| --- | --- | --- |
| Kition Desktop | The open pro suite for AI: 16 editors and an agent in one desktop app | [GitHub](https://github.com/KitionAI/kition) · [kition.ai](https://kition.ai) |
| Kition Showcase | Sample files for every kit | [GitHub](https://github.com/KitionAI/kition-showcase) · [kition.ai/showcase](https://kition.ai/showcase) |
| Kition SDK | Put Kition's editors in your product, and give the same files to your AI agent | [GitHub](https://github.com/KitionAI/kition-sdk) · [developer.kition.ai](https://developer.kition.ai) |
| `kition` command line | Install kits on demand and run them for your agent: `npx @kition/cli` | [developer.kition.ai](https://developer.kition.ai) · [Guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md) |
| Kition One | A self-hosted team workspace built on Kition's kits, with real-time co-editing; in development | [one.kition.ai](https://one.kition.ai) |
| Kit Harness Protocol (KHP) | The open protocol by which an AI agent uses a kit | [GitHub](https://github.com/kitharness/kitharness) · [kitharness.org](https://kitharness.org) |
| Kition Base | What Kition's kits are built on: the engine contract, the data model, the protocols and the editor | [GitHub](https://github.com/KitionPkg/kition-base) |
| Kition Tessera | The design system for kits | [GitHub](https://github.com/KitionAI/kition-tessera) · [tessera.kition.ai](https://tessera.kition.ai) |
| Kition Universe | A 3D map of the kits and what they make | [GitHub](https://github.com/KitionAI/kition-universe) · [universe.kition.ai](https://universe.kition.ai) |
| Kition Resources | The open fonts and the recordings of instruments the editors use | [GitHub](https://github.com/KitionAI/kition-resources) |

| Product line | Kits |
| --- | --- |
| Office | [Note](https://github.com/KitionAI/kition-note) · [Table](https://github.com/KitionAI/kition-table) · [Board](https://github.com/KitionAI/kition-board) · [Doc](https://github.com/KitionAI/kition-doc) · [Sheet](https://github.com/KitionAI/kition-sheet) · [Slide](https://github.com/KitionAI/kition-slide) · [PDF](https://github.com/KitionAI/kition-pdf) · [HTML](https://github.com/KitionAI/kition-html) |
| Design | **Photo** · [Vector](https://github.com/KitionAI/kition-vector) · [Layout](https://github.com/KitionAI/kition-layout) · [Design](https://github.com/KitionAI/kition-design) |
| Media | [Film](https://github.com/KitionAI/kition-film) · [Motion](https://github.com/KitionAI/kition-motion) |
| Engineering | [CAD](https://github.com/KitionAI/kition-cad) · [Scene](https://github.com/KitionAI/kition-scene) |
<!-- kition-family:end -->

## License

Apache-2.0 ([LICENSE](LICENSE)). Third-party licenses and notices are listed in [NOTICE](NOTICE)
and [docs/attribution.md](docs/attribution.md).

Portions of this kit are derived from a project dual-licensed under MIT or Apache-2.0, used here
under the MIT License and credited in [NOTICE](NOTICE).
