### Improved

- **Server:** one address has at most `RM_MAX_CONNECTIONS_PER_ADDRESS` connections open at once (64 by default); behind
  a trusted proxy the cap counts each client's open requests by its forwarded address instead. This machine keeps 8
  of the `RM_MAX_CONNECTIONS` for itself, so the health check is never shut out.
- **Server:** a connection with no request open for 5 minutes is closed, also over HTTP/2 when it answers pings, and
  a request body that sends nothing for 60 seconds is ended; an upload that keeps arriving still has no time limit.
- **Uploads:** the temporary files of an upload are removed when its request is dropped half way, as an HTTP/2
  client does when it cancels.
