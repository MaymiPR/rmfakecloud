# How notebooks are drawn

The web ui shows a document, and **Download** saves it, as a PDF with everything written on the reMarkable drawn in.
A PDF gets the notes on its own pages; a notebook gets a sheet per page. This page describes what the server draws
and where it differs from the reMarkable's own screen.

<p align="center">
  <img src="screenshots/reader.png" alt="A notebook page with one line written in each of the reMarkable's pens" width="49%">
  <img src="screenshots/reader-text.png" alt="A notebook page with typed text: a heading, bold text, a bullet and check boxes" width="49%">
</p>

The server draws with the [rmapi library](https://github.com/MaymiPR/rmapi-rs). The formats `.rm` 3 and 5 (software
2.x) and 6 (software 3.x, every current reMarkable) are read. A page in a format the server does not know is drawn
without its ink, and the rest of the document is still drawn.

A PDF comes out with its pages in the order the reMarkable shows them: a page added on the reMarkable is a sheet with
its template, a deleted page is left out. Ink on a PDF page is placed at 227 units an inch, centred on the page
horizontally and measured from its top, as the reMarkable places it. A notebook with no ink comes out as its blank sheets.

## What is drawn

| Part of a page | How |
|---|---|
| Layers | In their order, bottom layer first. A layer hidden on the reMarkable is left out, as in the reMarkable's own export |
| Pens | After the pen models of [rmc](https://github.com/ricklupton/rmc): a ballpoint gets thicker and darker with pressure, a paintbrush thins out when it moves fast, a pencil and a mechanical pencil leave a graphite grain instead of a solid line, a highlighter and a shader are see-through. A calligraphy pen and a marker are drawn at the width the page stores, which already holds the pressure and the nib's angle, and a shader of a chosen colour at the opacity stored with it (compared with a Paper Pro Move's screen). Colours are the reMarkable's palette as its screen shows it, or the exact colour a page stores |
| Typed text | In its true order, laid out like the reMarkable lays it out: titles and the first subheading in a serif, body text, the second subheading, bold and italic in a sans serif, at the sizes and line distances of the reMarkable's screen. Letters are drawn as outlines, and the same text is in the PDF invisibly, so a viewer can search and select it |
| Ink beside text | Moved to the line of text it was written next to |
| Highlighted text of a PDF | As a see-through mark over the text |
| Page background | The reMarkable's own template file, when it has been added ([INSTALL.md](INSTALL.md#page-templates)): every path and text of the template, in a light grey. Without the file, lines, margin, checklist, grid, dots and hexagons are drawn from the template's name |
| Lists | Bullets (a dot, a ring, then a dash for deeper levels), check boxes (a ticked one filled, with its text struck through), and numbered lists, each at any depth |
| Paper size | The screen of the reMarkable the page was written on: what the page says (current software writes it), else the document's settings, else `RM_PAGE_SIZE`, else the reMarkable 1 and 2's 1404 x 1872 |
| Long pages | A page scrolled beyond one screen gets a longer sheet |

## Where it differs from the reMarkable

- **Text font:** the reMarkable's own fonts (reMarkable Sans and reMarkable Serif) cannot be shipped. Typed text is set
  in [IBM Plex Sans](https://github.com/IBM/plex) and [Noto Serif](https://notofonts.github.io/), both under the SIL
  Open Font License and shipped with the [rmapi library](https://github.com/MaymiPR/rmapi-rs), which chose them by
  measuring the reMarkable's own PDF export: Plex Sans has its x-height and cap height at its sizes, and second
  subheadings are Medium as on the reMarkable. Letters these fonts lack come from Noto Sans. The letters differ a
  little in shape.
- **Templates:** the reMarkable does not sync its templates. A page on a template whose file has not been added, and
  that is not one of the families above, is drawn on blank paper, and the server log names it:
  `page template "..." is not among the template files, the page stays blank`. Landscape templates are not drawn yet.
- **Numbered lists:** numbers are drawn `1.`, `a.`, `i.` by depth. That is a common convention, not checked against
  the reMarkable's screen.
- **List codes:** the codes for numbered lists and for indented items (8 to 11) are not in any public description of
  the format; they were read from a page written on a Paper Pro Move with software 3.29. A code the server does not
  know is drawn as plain text and named in the log: `text style code N is not known to this server`.
- **Not drawn:** pictures pasted into a page.

## Checking a page

The reader and the export are tested in the rmapi library, on the sample pages of rmc's test suite (MIT); this server
keeps the same samples in [`tests/fixtures/rm6`](../tests/fixtures/rm6) for its Obsidian tests. With `LOGLEVEL=debug`
the server log says which paper size each page was drawn on: `page 1: paper 820x1458`.
