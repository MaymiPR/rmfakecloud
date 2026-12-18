# Blocking repeated failed sign-ins with fail2ban

On a server reachable from the internet, [fail2ban](https://github.com/fail2ban/fail2ban) can block an address after
a number of failed sign-ins. rmfakecloud logs each one as `login failed ip: <address>`.

The server has to see the client's real address behind the reverse proxy: set `RM_TRUST_PROXY=1`, and
`RM_TRUSTED_PROXIES` with the proxy's address when it does not connect from this machine itself (a server in a
container sees a proxy in another container at that container's address, and one on the host at the network's
gateway)
([CONFIGURATION.md](../CONFIGURATION.md)). An address a client writes into `X-Forwarded-For` itself is not taken.

## The jail

In `/etc/fail2ban/jail.local`, with the name of the systemd unit that runs the server in `journalmatch`, and the ban
action that suits the machine:

```ini
[rmfakecloud]
enabled      = true
filter       = rmfakecloud
action       = iptables-multiport[name=HTTP, port="http,https"]
journalmatch = _SYSTEMD_UNIT=docker-rmfakecloud.service
```

With Docker Compose the log is in Docker, not in a unit: point a `logpath` at a file the server writes with
`RM_LOGFILE` instead of `journalmatch`.

## The filter

In `/etc/fail2ban/filter.d/rmfakecloud.conf`:

```ini
[Definition]
failregex = ^.*login failed ip:\s+<ADDR>.*$
```

Restart fail2ban to load both.

**Check:** `fail2ban-client status rmfakecloud` shows the jail.
