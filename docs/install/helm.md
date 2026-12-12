# Installing with Helm

The chart in [`helm/`](../../helm) runs rmfakecloud on Kubernetes with the image `ghcr.io/maymipr/rmfakecloud-rs`.

> **Note:** the chart comes from the original project and has not been run with this image yet. Reports are welcome.

## Install

```sh
git clone https://github.com/MaymiPR/rmfakecloud-rs
cd rmfakecloud-rs/helm
```

Edit `values.yaml`: at least `rmfakecloud.jwt_secret_key` (make one with `openssl rand -base64 48`) and
`rmfakecloud.storage_url`, and the storage class under `persistence`. The settings are those of
[CONFIGURATION.md](../CONFIGURATION.md); instead of writing them into `values.yaml`, `existingSecret` can name a secret
that holds them as environment variables.

```sh
helm install rmfakecloud .
```

## The first account

The first sign-in in the web ui creates its account as an administrator. From the command line instead:

```sh
POD=$(kubectl get pods -l app.kubernetes.io/name=rmfakecloud -o jsonpath='{.items[0].metadata.name}')
kubectl exec "$POD" -- /rmfakecloud-docker setuser -u NAME -a
```

Without `-p` it prints a random password once. `setuser -u NAME -p PASSWORD -a` sets one.
