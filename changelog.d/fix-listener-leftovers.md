### Improved

- **Server:** the cap per address also counts the requests one address has open on all its connections together, and
  an IPv6 address counts by its /64. A connection whose client takes nothing of its answer for 60 seconds is closed,
  and one HTTP/2 connection takes 32 requests at once.
- **MQTT:** the listener has the same cap per address as HTTP, and a connection takes its place before its TLS
  handshake, which has 15 seconds.
