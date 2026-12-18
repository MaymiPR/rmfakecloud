### Fixed

- Unpair from the web takes only a device of the account: one it paired, unpaired before or has linked. Any other id is
  not found, whether or not another account has it, and nothing is written, so an account's list of unpaired devices
  grows only with its own devices. Device ids longer than 128 characters are refused, also at pairing.
- Changes to an account's profile at the same time no longer overwrite each other: each is read, changed and written
  while no other change of that profile runs. This covers every change the server makes: an unpair, a password or
  user change, a password stored again at sign-in, an integration added, edited, removed or connected, a cloud
  account's new refresh token, the Obsidian vault under Import files, retired integrations taken off at start, and
  a rename. The lock is the same for every spelling of the account's name and for its former names.
- The last administrator can no longer demote themselves by writing their name in other letters on a data folder
  that ignores case.
- A password change, by the account or by an administrator, closes the account's open web ui MQTT sessions at once;
  before, they stayed open until their next connect.
- A user token without a device id is refused by the sync api and by MQTT, and pairing without a device id is
  refused: such a token could never be unpaired.
