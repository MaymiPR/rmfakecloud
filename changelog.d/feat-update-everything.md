### New

- Tablets: an update plan lists in order what a tablet can update, a backup first, then Vellum's mods, then this
  server's extras, and names a newer software version with the mods that have no version for it
  (`/ui/api/tablets/{id}/update-plan`). One confirmation runs exactly the steps listed and stops at the first that
  fails; installing the software stays its own press. See [tablet-queue.md](../docs/usage/tablet-queue.md).
