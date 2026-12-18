# Installing with Helm

The chart in [`helm/`](../../helm) runs rmfakecloud on Kubernetes with the image `ghcr.io/maymipr/rmfakecloud-rs`.

The chart is installed on a [kind](https://kind.sigs.k8s.io/) cluster on every change (CI's `helm` job).

## Install

```sh
git clone https://github.com/MaymiPR/rmfakecloud-rs
cd rmfakecloud-rs/helm
```

Edit `values.yaml`: at least `rmfakecloud.jwt_secret_key` (make one with `openssl rand -base64 48`) and
`rmfakecloud.storage_url`. The data goes to a volume of the cluster's default storage class; set
`persistence.storageClassName` for another. `persistence.enabled: false` keeps the data only as long as the pod, for a
try. The settings are those of
[CONFIGURATION.md](../CONFIGURATION.md); instead of writing them into `values.yaml`, `existingSecret` can name a secret
that holds them as environment variables.

The image is the release the chart is made for, the `appVersion` in `helm/Chart.yaml`. `image.tag` chooses another:
a release's tag, for example `v1.2.0`, or `latest`, which follows every change to the project.

```sh
helm install rmfakecloud .
```

## The first account

The first sign-in in the web ui creates its account as an administrator. From the command line instead:

```sh
POD=$(kubectl get pods -l app.kubernetes.io/name=rmfakecloud -o jsonpath='{.items[0].metadata.name}')
kubectl exec "$POD" -- /rmfakecloud-rs setuser -u NAME -a
```

Without `-p` it prints a random password once. `setuser -u NAME -p PASSWORD -a` sets one.
