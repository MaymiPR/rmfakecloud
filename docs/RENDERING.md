# How notebooks are drawn

The web ui shows a document, and **Download** saves it, as a PDF with everything written on the reMarkable drawn in.
A PDF gets the notes on its own pages; a notebook gets a sheet per page. This page describes what the server draws
and where it differs from the reMarkable's own screen.

<p align="center">
  <img src="screenshots/reader.png" alt="A notebook page with one line written in each of the reMarkable's pens" width="49%">
  <img src="screenshots/reader-text.png" alt="A notebook page with typed text: a heading, bold text, a bullet and check boxes" width="49%">
</p>

The formats `.rm` 3 and 5 (software 2.x) and 6 (software 3.x, every current reMarkable) are read. A page in a
format the server does not know is left out, and the rest of the document is still drawn.

## What is drawn

| Part of a page | How |
|---|---|
| Layers | In their order, bottom layer first. A layer hidden on the reMarkable is left out, as in the reMarkable's own export |
| Pens | After the pen models of [rmc](https://github.com/ricklupton/rmc): a ballpoint gets thicker and darker with pressure, a marker and a calligraphy pen follow the tilt, a paintbrush thins out when it moves fast, a pencil and a mechanical pencil leave a graphite grain instead of a solid line, a highlighter and a shader are see-through. Colours are the reMarkable's palette, or the exact colour a page stores |
| Typed text | In its true order, with headings, bold and italic, in the PDF's built-in Helvetica |
| Lists | Bullets (a dot, a ring, then a dash for deeper levels), check boxes with their tick, and numbered lists, each at any depth |
| Ink beside text | Moved to the line of text it was written next to |
| Highlighted text of a PDF | As a see-through mark over the text |
| Page background | Drawn from the template's name: lines, margin, checklist, grid and dots, each small, medium or large |
| Paper size | The screen of the reMarkable the page was written on: what the page says (current software writes it), else the document's settings, else `RM_PAGE_SIZE`, else the reMarkable 1 and 2's 1404 x 1872 |
| Long pages | A page scrolled beyond one screen gets a longer sheet |

## Where it differs from the reMarkable

- **Text font:** the reMarkable's own font cannot be shipped, so typed text is set in Helvetica. A long paragraph can
  break at a different word than on the reMarkable. Characters outside Western European ones show as `?`.
- **Templates:** the reMarkable does not sync its template images. Templates other than the five families above
  (planners, music, perspective and others) leave the page blank, and the server log names them:
  `page template "..." is not one this server can draw`.
- **Numbered lists:** numbers are drawn `1.`, `a.`, `i.` by depth. That is a common convention, not checked against
  the reMarkable's screen.
- **List codes:** the codes for numbered lists and for indented items (8 to 11) are not in any public description of
  the format; they were read from a page written on a Paper Pro Move with software 3.29. A code the server does not
  know is drawn as plain text and named in the log: `text style code N is not known`.
- **Not drawn:** pictures pasted into a page.

## Checking a page

The sample pages in [`tests/fixtures/rm6`](../tests/fixtures/rm6) (from rmc's test suite, MIT) are the tests. To look
at what the server makes of them:

```sh
RM_VISUAL_OUT=/tmp/pages cargo test visual -- --ignored
```

It writes one PDF per sample page to `/tmp/pages`. The server log says which paper size each document was drawn on:
`page 1: paper 820x1458 (from the page)`.
