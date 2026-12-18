### Fixed

- Unpair from the web takes only a device of the account: one it paired, unpaired before or has linked. Any other id is
  not found, whether or not another account has it, and nothing is written, so an account's list of unpaired devices
  grows only with its own devices. Device ids longer than 128 characters are refused, also at pairing.
- Changes to an account's profile at the same time (an unpair, a password change, a password stored again at sign-in)
  no longer overwrite each other: each is read, changed and written while no other change of that profile runs.
- A password change, by the account or by an administrator, closes the account's open web ui MQTT sessions at once;
  before, they stayed open until their next connect.
- A user token without a device id is refused by the sync api and by MQTT, and pairing without a device id is
  refused: such a token could never be unpaired.
