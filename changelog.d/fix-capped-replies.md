### New

- `blobs report USER [KEEP]` counts the blobs none of the last roots reaches; it removes nothing.

### Fixed

- Uploads stop when the data disk has less than `RM_DISK_FLOOR_MB` free (1024 by default) and past
  `RM_MAX_UPLOAD_MB` (4096 by default); the tablet is told the cap, and a free space that can not be read refuses
  nothing.
- Replies from integrations, calendars and the S3 mirror are read with a size cap as they arrive, and an email, an
  export to an integration and a shared page from the tablet have caps of their own (128 MB, 512 MB, 32 MB).
