### Improved

- **Web ui:** a reMarkable document uploaded as a copy is unpacked from its file as it is read, not held in memory.
- **Server:** the temporary files of an upload the server was stopped in the middle of are removed at the next start.
- **Screen sharing over MQTT:** the start log says "this machine only" only when MQTT listens there, and plain MQTT
  on this machine logs a warning that a reMarkable before software 3.27 reaches it only through a proxy here.

### Known issues

- **Upgrading:** a setup without `TLS_CERT` and `TLS_KEY` that publishes port 8883 no longer has screen sharing on
  a reMarkable before software 3.27, since plain MQTT now listens on this machine only. Set `TLS_CERT` and `TLS_KEY`,
  or `MQTT_LISTEN_ADDRESS` for a proxy in another container that ends TLS; software 3.27 and later is not affected.
