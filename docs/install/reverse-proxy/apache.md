# Apache in front of rmfakecloud

A virtual host for [Apache](https://httpd.apache.org/docs/2.4/mod/mod_proxy.html) that serves rmfakecloud over
HTTPS. It needs `mod_proxy`, `mod_proxy_http`, `mod_proxy_wstunnel`, `mod_rewrite` and `mod_ssl`.

```apache
<VirtualHost *:443>
    ServerName rmfakecloud.example.com
    SSLEngine on
    SSLCertificateFile    /etc/ssl/rmfakecloud.example.com/fullchain.pem
    SSLCertificateKeyFile /etc/ssl/rmfakecloud.example.com/privkey.pem

    ProxyRequests Off
    ProxyPass        / http://localhost:3000/
    ProxyPassReverse / http://localhost:3000/

    # the reMarkable's notifications are a WebSocket
    RewriteEngine on
    RewriteCond %{HTTP:Upgrade} websocket [NC]
    RewriteCond %{HTTP:Connection} upgrade [NC]
    RewriteRule ^/?(.*) "ws://localhost:3000/$1" [P,L]
</VirtualHost>
```

Set `STORAGE_URL=https://rmfakecloud.example.com`, `RM_HTTPS_COOKIE=1` and `RM_TRUST_PROXY=1` for the server (and `RM_TRUSTED_PROXIES` with the proxy's
address when it does not connect from this machine itself, as a server in a container sees it at its network's
gateway).

**Check:** `apachectl configtest` prints `Syntax OK`; after `apachectl graceful`, `https://rmfakecloud.example.com`
shows the sign-in page.
