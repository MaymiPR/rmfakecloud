### Fixed

- An unpaired device's old token no longer connects to MQTT: MQTT checks a token by the same rule as the sync api (the
  account still exists, the token is not older than the unpair, a web session not ended by a password change). Unpair
  also closes what the device has open at once: its notifications websocket and its MQTT sessions.
- Unpair of a linked tablet says in its confirmation that the tablet's interface restarts once.
