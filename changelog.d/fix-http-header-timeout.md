### Improved

- **Server:** a connection that has not sent a request's headers within 30 seconds is closed, over HTTP and HTTPS
  alike. Uploads, downloads and the live updates of the web ui have no such limit. Stopping a server without TLS
  waits at most 5 seconds for requests still open, as one with TLS does.
