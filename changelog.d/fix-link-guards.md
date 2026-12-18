### Improved

- **Link a tablet** over the home network shows the tablet's host key fingerprint first, with where to compare it
  (over USB): the password field opens only once **This is my tablet** is ticked, and the password goes only to that
  key.
- **`RM_HOME_NETWORKS`** names the home network the root password may go to. In a container, where the server cannot
  see the home network, the dialog says so and names the setting.
- **Connect** gives one answer after one fixed wait for a failed lookup, a closed port, silence or another device,
  and shows a fingerprint only for an address the password may go to. A tablet not linked yet keeps its first host
  key for 10 minutes: another key answering says so, with both fingerprints.
- **Link over Tailscale** writes nothing on a node that is not a reMarkable, and takes a `100.64.0.0/10` address only
  from a server on a tailnet itself, or by the tablet's MagicDNS name.
- The link's tries are counted also by the address a name is looked up to.
