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
