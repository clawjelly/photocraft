# Slice Studio

Slice Studio (Window › Slice Studio) is PhotoCraft's counterpart of the Export Persona's Slice Studio in
Affinity Photo: a list of export slices kept in the document, each with its own bounds, format, scale and
file name, written with one click or after every save.

It is separate from the Photoshop-style web slices (Slice tool, Save for Web), which tile the canvas and never
overlap. Studio slices overlap freely, and every enabled slice is written in full. They are stored in the
document (`.pcraft`, under `slices.studio`); a PSD does not hold them.

## Making slices

- **From Layers** makes one slice for each selected layer or layer folder (or the active layer). The slice
  follows the layer: it is re-fitted to the layer's bounds, layer effects included, plus its padding, after every
  edit. A folder is sliced by the bounds of its visible contents. Empty layers are skipped and reported.
- **New Slice** makes a slice over the whole canvas, to resize by hand.
- **X, Y, W, H** set the exact bounds in document pixels. Setting them by hand fixes the slice (it stops
  following its layer, but remembers it); **Follow the layer's bounds** makes it follow again.
- **Padding** grows a following slice on every side.
- A slice is cut at the canvas edge when it is written.

## Export settings

Each slice has a **format** (PNG, JPEG, WebP, GIF), a **quality** (JPEG and WebP), a **scale** (0.01 to 16; the
region is cropped first and scaled after, so a small slice at 4× never renders the whole canvas at 4×) and an
**Only this layer** option that writes just the followed layer or folder on a transparent background, instead of
the document's composite inside the bounds.

Files go to the **Folder**: an absolute path, or one below the folder of the document's file. Left empty it is
`<document>-slices` beside the document. A relative folder can't leave the document's folder (`..` is refused);
use an absolute path to write elsewhere. An unsaved document has no folder until it is saved or given an
absolute one.

## File names

The **File Name** of a slice is a template without extension (the format adds it). The default is
`{filename}_{slice}`.

| Token | Value |
| --- | --- |
| `{filename}` | The document's file name without extension |
| `{slice}` | The slice's name |
| `{layer}` | The name of the layer or folder the slice follows (empty for a fixed slice with none) |
| `{index}` | The slice's 1-based position in the list |
| `{width}`, `{height}` | The written image's size in pixels |
| `{x}`, `{y}` | The slice's position in document pixels |
| `{scale}` | The scale (`1`, `2`, `1.5`) |
| `{ext}` | The format's extension (`png`, `jpg`, `webp`, `gif`) |
| `{date}` | Today's UTC date, `YYYY-MM-DD` |

`{token:upper}` and `{token:lower}` change case, `{index:3}` pads a number to three digits (1 to 9), and `{{` and
`}}` are literal braces. Values are made file-name safe (a layer called `Logo/Dark` becomes `Logo_Dark`); the
template's own text may not hold path separators or reserved characters, so a name can't leave the folder.
Unknown tokens and unmatched braces are refused when the template is set. Two slices that expand to the same name
(ignoring case) don't overwrite each other: the first writes it and the other is reported, so give one of them a
different name or add `{index}`.

## Exporting

- **Export All** writes every enabled slice. An error in one slice doesn't stop the others, and every failure is
  listed.
- **Export slices when the document is saved** writes them after each save of the document, as Generate › Image
  Assets does. The status line says where they went; failures are listed in a notice.

## Commands

Everything the panel does is an engine command, so scripts and agents can drive it (`docs/control-protocol.md`):

| Command | What it does |
| --- | --- |
| `sliceStudio.add` | New slices: `layers`/`layer` (following), `rect` or `x`/`y`/`width`/`height` (fixed), or the whole canvas; settings fields as in `set` |
| `sliceStudio.set` | Changes `slice`/`slices`: `name`, `enabled`, `format`, `quality`, `scale`, `template`, `isolate`, `padding`, bounds, `layer`, `follow` |
| `sliceStudio.delete`, `sliceStudio.move` | Remove a slice, or move it in the list (which numbers `{index}`) |
| `sliceStudio.settings` | The document's export `folder` and `exportOnSave` |
| `sliceStudio.list` | The slices with their computed file names, sizes and problems |
| `sliceStudio.export` | Writes the enabled slices, or the `slices` named; `folder` for this run only |

## Limits

- Native builds only: the web build can't write files, so the export commands refuse there.
- A slice's source region and its written image are each limited to 64 megapixels.
- At most 10,000 slices per document.
