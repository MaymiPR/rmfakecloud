### Improved

- **Screen sharing over MQTT:** the Compose example no longer publishes port 8883 (only software before 3.27 uses
  it, and it needs TLS); a room's participant is told apart by account and client id; connections are capped.
