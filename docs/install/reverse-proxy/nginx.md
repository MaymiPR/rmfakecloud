# nginx in front of rmfakecloud

A site for [nginx](https://nginx.org/en/docs/http/ngx_http_proxy_module.html) that serves rmfakecloud over HTTPS. The
certificate paths are those [Certbot](https://certbot.eff.org/) writes; use your own.

```nginx
server {
    listen 443 ssl;
    server_name rmfakecloud.example.com;

    ssl_certificate     /etc/letsencrypt/live/rmfakecloud.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/rmfakecloud.example.com/privkey.pem;

    # documents can be large; the web ui accepts files up to 1 GiB
    client_max_body_size 1024M;

    # the live web ui (server-sent events) and the notifications must not wait in a buffer
    proxy_buffering off;
    proxy_request_buffering off;

    location / {
        proxy_pass http://localhost:3000/;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_redirect http:// https://;

        # the reMarkable's notifications are a WebSocket
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_read_timeout 1h;
    }
}
```

Set `STORAGE_URL=https://rmfakecloud.example.com`, `RM_HTTPS_COOKIE=1` and `RM_TRUST_PROXY=1` for the server (and `RM_TRUSTED_PROXIES` with the proxy's
address when it does not connect from this machine itself: a server in a container sees a proxy in another
container at that container's address, and one on the host at the network's gateway), and
close port 3000 to everything but nginx.

**Check:** `https://rmfakecloud.example.com` shows the sign-in page, and the web ui's list updates by itself when the
reMarkable syncs.
