#!/usr/bin/env bash
# One-time AWS setup for poe-agent (task P0.2). Run with an admin profile for account 438465161071:
#
#   AWS_PROFILE=<admin> BUDGET_EMAIL=<you@example.com> CA_PEM=<path/to/ca.pem> ./setup.sh
#
# Creates, all idempotently:
#   - a Roles Anywhere trust anchor (our offline CA) and profile in ap-southeast-2
#   - one IAM role per host (poe-agent-desktop, poe-agent-wraeclast), each trusting only certificates
#     whose CN matches the role name, with an inline policy that can only invoke the au. Sonnet 5.5
#     and Haiku 5.5 inference profiles
#   - a USD 20/month cost budget with email alerts at 80% actual and 100% forecast
set -euo pipefail

: "${BUDGET_EMAIL:?set BUDGET_EMAIL}"
: "${CA_PEM:?set CA_PEM to the CA certificate path}"
ACCOUNT=438465161071
REGION=ap-southeast-2
HOSTS=(poe-agent-desktop poe-agent-wraeclast)
HERE="$(cd "$(dirname "$0")" && pwd)"
export AWS_PAGER=""

# aws.exe on Windows ends lines with \r; strip it so captured values compare cleanly.
awsq() { aws "$@" | tr -d '\r'; }
# Native Windows tools need Windows paths when run from Git Bash.
native_path() { if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi; }
PERMISSIONS="$(cat "$HERE/bedrock-invoke-policy.json")"

actual=$(awsq sts get-caller-identity --query Account --output text)
[[ "$actual" == "$ACCOUNT" ]] || { echo "wrong account: $actual (want $ACCOUNT)" >&2; exit 1; }

# 1. Trust anchor
anchor_arn=$(awsq rolesanywhere list-trust-anchors --region "$REGION" \
  --query "trustAnchors[?name=='poe-agent'].trustAnchorArn | [0]" --output text)
if [[ "$anchor_arn" == "None" ]]; then
  ca_body=$(python -c "import sys,json;print(json.dumps(open(sys.argv[1]).read()))" "$(native_path "$CA_PEM")" | tr -d '\r')
  anchor_arn=$(awsq rolesanywhere create-trust-anchor --region "$REGION" --name poe-agent --enabled \
    --source "{\"sourceType\":\"CERTIFICATE_BUNDLE\",\"sourceData\":{\"x509CertificateData\":$ca_body}}" \
    --query trustAnchor.trustAnchorArn --output text)
  echo "created trust anchor $anchor_arn"
else
  echo "trust anchor exists: $anchor_arn"
fi

# 2. Roles
role_arns=()
for host in "${HOSTS[@]}"; do
  trust=$(sed -e "s|__CN__|$host|" -e "s|__TRUST_ANCHOR_ARN__|$anchor_arn|" "$HERE/trust-policy.template.json")
  if aws iam get-role --role-name "$host" >/dev/null 2>&1; then
    aws iam update-assume-role-policy --role-name "$host" --policy-document "$trust"
    echo "updated role $host"
  else
    aws iam create-role --role-name "$host" --assume-role-policy-document "$trust" \
      --max-session-duration 3600 --description "poe-agent Bedrock access for $host" \
      --tags Key=project,Value=poe-agent >/dev/null
    echo "created role $host"
  fi
  aws iam put-role-policy --role-name "$host" --policy-name bedrock-invoke \
    --policy-document "$PERMISSIONS"
  role_arns+=("arn:aws:iam::$ACCOUNT:role/$host")
done

# 3. Roles Anywhere profile (session policy-free; the role policies do the limiting)
profile_arn=$(awsq rolesanywhere list-profiles --region "$REGION" \
  --query "profiles[?name=='poe-agent'].profileArn | [0]" --output text)
if [[ "$profile_arn" == "None" ]]; then
  profile_arn=$(awsq rolesanywhere create-profile --region "$REGION" --name poe-agent --enabled \
    --role-arns "${role_arns[@]}" --duration-seconds 3600 \
    --query profile.profileArn --output text)
  echo "created profile $profile_arn"
else
  aws rolesanywhere update-profile --region "$REGION" --profile-id "${profile_arn##*/}" \
    --role-arns "${role_arns[@]}" >/dev/null
  echo "profile exists: $profile_arn"
fi

# 4. Budget
if aws budgets describe-budget --account-id "$ACCOUNT" --budget-name poe-agent-monthly >/dev/null 2>&1; then
  echo "budget exists"
else
  aws budgets create-budget --account-id "$ACCOUNT" \
    --budget '{"BudgetName":"poe-agent-monthly","BudgetLimit":{"Amount":"20","Unit":"USD"},"TimeUnit":"MONTHLY","BudgetType":"COST"}' \
    --notifications-with-subscribers "[
      {\"Notification\":{\"NotificationType\":\"ACTUAL\",\"ComparisonOperator\":\"GREATER_THAN\",\"Threshold\":80,\"ThresholdType\":\"PERCENTAGE\"},
       \"Subscribers\":[{\"SubscriptionType\":\"EMAIL\",\"Address\":\"$BUDGET_EMAIL\"}]},
      {\"Notification\":{\"NotificationType\":\"FORECASTED\",\"ComparisonOperator\":\"GREATER_THAN\",\"Threshold\":100,\"ThresholdType\":\"PERCENTAGE\"},
       \"Subscribers\":[{\"SubscriptionType\":\"EMAIL\",\"Address\":\"$BUDGET_EMAIL\"}]}]"
  echo "created budget poe-agent-monthly (USD 20)"
fi

echo
echo "trust anchor: $anchor_arn"
echo "profile:      $profile_arn"
printf "role:         %s\n" "${role_arns[@]}"
