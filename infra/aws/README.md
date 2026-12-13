# AWS setup (P0.2)

Bedrock access for poe-agent in account `438465161071`, region `ap-southeast-2`.

Each host gets an IAM role through **IAM Roles Anywhere**: the host proves its identity with an
X.509 certificate signed by our own offline CA, and receives temporary credentials. There are no
long-lived access keys.

| Host | Role | Certificate CN |
|---|---|---|
| Windows desktop | `poe-agent-desktop` | `poe-agent-desktop` |
| Wraeclast | `poe-agent-wraeclast` | `poe-agent-wraeclast` |

Each role trusts only certificates with its own CN, from our trust anchor, and can only call
`bedrock:InvokeModel*` on the `au.anthropic.claude-sonnet-5-5` and `au.anthropic.claude-haiku-5-5`
inference profiles (and their underlying models when called through those profiles).

A `poe-agent-monthly` cost budget of USD 20 emails at 80% actual and 100% forecast spend.

## Files

- `bedrock-invoke-policy.json`: the role permission policy.
- `trust-policy.template.json`: the role trust policy; `setup.sh` fills in the CN and trust anchor.
- `pki.py`: creates the CA, host keys and CSRs, and signs CSRs. Needs Python `cryptography`.
- `setup.sh`: creates the trust anchor, roles, Roles Anywhere profile and budget. Idempotent.

## Where the keys live (never in this repo)

- `~/.poe-agent/pki/ca/` on the desktop: `ca.key` (CA private key, owner-only ACL) and `ca.pem`.
- `~/.poe-agent/pki/` on each host: the host's `.key` (owner-only), `.pem` certificate and `ca.pem`.
  Each host key was generated on its own host; only CSRs and certificates were copied.
- `~/.poe-agent/bin/aws_signing_helper` on each host: v1.8.7, SHA-256 checked against the AWS release.

Host certificates expire after one year (2027-12-13). Renew with `pki.py sign` on a new CSR.

## Created resources (2026-12-13)

- Trust anchor: `arn:aws:rolesanywhere:ap-southeast-2:438465161071:trust-anchor/35d4b22b-d8eb-442f-9219-bfd7206341b8`
- Profile: `arn:aws:rolesanywhere:ap-southeast-2:438465161071:profile/ac70daa4-324e-4f5e-9eb6-4efcd060f00b`
- Roles: `arn:aws:iam::438465161071:role/poe-agent-desktop`, `arn:aws:iam::438465161071:role/poe-agent-wraeclast`
- Budget: `poe-agent-monthly`, USD 20/month, emails at 80% actual and 100% forecast

Both hosts have a `poe-agent` profile in `~/.aws/config` (backup of the previous file at
`~/.aws/config.bak-poe-agent`). Verified from each host: Sonnet 5.5 and Haiku 5.5 through the
`au.` profiles succeed, while `global.anthropic.claude-sonnet-5-5` and `au.anthropic.claude-sonnet-4-6`
are denied. The desktop certificate cannot assume the Wraeclast role.

## Run it

```bash
AWS_PROFILE=<admin profile> BUDGET_EMAIL=<email> CA_PEM=~/.poe-agent/pki/ca/ca.pem ./infra/aws/setup.sh
```

Then add a profile on each host. The desktop's `~/.aws/config`:

```ini
[profile poe-agent]
region = ap-southeast-2
credential_process = C:\Users\sathy\.poe-agent\bin\aws_signing_helper.exe credential-process --certificate C:\Users\sathy\.poe-agent\pki\desktop\poe-agent-desktop.pem --private-key C:\Users\sathy\.poe-agent\pki\desktop\poe-agent-desktop.key --trust-anchor-arn <TRUST_ANCHOR_ARN> --profile-arn <PROFILE_ARN> --role-arn arn:aws:iam::438465161071:role/poe-agent-desktop
```

On Wraeclast, the same with the Linux paths and `poe-agent-wraeclast`.

`AWS_BEARER_TOKEN_BEDROCK` (a Bedrock API key) takes precedence over the profile for Bedrock calls.
Keep it unset in poe-agent's environment so calls use the role.
