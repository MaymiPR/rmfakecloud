### Improved

- **Integrations:** answers to the web app carry no password or token, only whether one is saved. A saved one is
  kept when the field is left empty only for the same address, share and user; with another one it is asked again.
- **First start:** the setup code for the first account goes to the server's standard error whatever `LOG_LEVEL` is,
  and never into the log file.
- **Signing in to the web ui:** the page keeps who signed in, never the session token, which stays in the HttpOnly
  cookie. Scripts that sign in without asking for JSON still get the token, as before.
- **Signing in:** an address gets 10 failed tries in 15 minutes and an account 50, then waits (429 with
  Retry-After; the log line still says `login failed ip:` for fail2ban). A name with no account takes as long as a
  wrong password. Passwords are stored with Argon2id at 19 MiB and two passes; one stored before is stored again at
  its next sign-in.
- **Accounts:** a web ui session follows the account as it is now. Changing a password signs the account out
  everywhere but in the browser that changed it, removing an account signs it out, and an administrator who is no
  longer one is signed out and comes back as a user. Sessions from before this version end at the first password
  change, so everyone signed in then signs in once more.
- **Devices:** a removed device stops syncing at once instead of when its token ends, and the name of a removed
  account can not be given to a new one.
