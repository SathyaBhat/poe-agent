"""Small offline CA for IAM Roles Anywhere.

Two subcommands, so host private keys never leave their host:

  python pki.py init-ca  --dir DIR
      Creates DIR/ca.key (keep private) and DIR/ca.pem (uploaded to the trust anchor).

  python pki.py host-key --dir DIR --cn poe-agent-wraeclast
      Run on the host. Creates DIR/<cn>.key and DIR/<cn>.csr. Only the CSR leaves the host.

  python pki.py sign     --ca-dir DIR --csr FILE --out FILE [--days 365]
      Run where the CA key lives. Signs a CSR as a client certificate.

Requires the `cryptography` package.
"""

import argparse
import datetime as dt
import os
import sys
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

ORG = "poe-agent"


def _write_private(path: Path, data: bytes) -> None:
    if path.exists():
        sys.exit(f"refusing to overwrite {path}")
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as f:
        f.write(data)


def _key_pem(key) -> bytes:
    return key.private_bytes(
        serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption(),
    )


def init_ca(d: Path, days: int) -> None:
    d.mkdir(parents=True, exist_ok=True)
    key = ec.generate_private_key(ec.SECP384R1())
    name = x509.Name([
        x509.NameAttribute(NameOID.ORGANIZATION_NAME, ORG),
        x509.NameAttribute(NameOID.COMMON_NAME, f"{ORG} roles anywhere CA"),
    ])
    now = dt.datetime.now(dt.timezone.utc)
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - dt.timedelta(minutes=5))
        .not_valid_after(now + dt.timedelta(days=days))
        .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
        .add_extension(
            x509.KeyUsage(
                digital_signature=True, key_cert_sign=True, crl_sign=True,
                content_commitment=False, key_encipherment=False, data_encipherment=False,
                key_agreement=False, encipher_only=False, decipher_only=False,
            ),
            critical=True,
        )
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(key, hashes.SHA256())
    )
    _write_private(d / "ca.key", _key_pem(key))
    (d / "ca.pem").write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    print(f"CA written to {d} (valid {days} days)")


def host_key(d: Path, cn: str) -> None:
    d.mkdir(parents=True, exist_ok=True)
    key = ec.generate_private_key(ec.SECP256R1())
    csr = (
        x509.CertificateSigningRequestBuilder()
        .subject_name(x509.Name([
            x509.NameAttribute(NameOID.ORGANIZATION_NAME, ORG),
            x509.NameAttribute(NameOID.COMMON_NAME, cn),
        ]))
        .sign(key, hashes.SHA256())
    )
    _write_private(d / f"{cn}.key", _key_pem(key))
    (d / f"{cn}.csr").write_bytes(csr.public_bytes(serialization.Encoding.PEM))
    print(f"key and CSR for {cn} written to {d}")


def sign(ca_dir: Path, csr_path: Path, out: Path, days: int) -> None:
    ca_key = serialization.load_pem_private_key((ca_dir / "ca.key").read_bytes(), None)
    ca_cert = x509.load_pem_x509_certificate((ca_dir / "ca.pem").read_bytes())
    csr = x509.load_pem_x509_csr(csr_path.read_bytes())
    if not csr.is_signature_valid:
        sys.exit("CSR signature is invalid")
    now = dt.datetime.now(dt.timezone.utc)
    not_after = min(now + dt.timedelta(days=days), ca_cert.not_valid_after_utc)
    cert = (
        x509.CertificateBuilder()
        .subject_name(csr.subject)
        .issuer_name(ca_cert.subject)
        .public_key(csr.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - dt.timedelta(minutes=5))
        .not_valid_after(not_after)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(
            x509.KeyUsage(
                digital_signature=True, key_cert_sign=False, crl_sign=False,
                content_commitment=False, key_encipherment=False, data_encipherment=False,
                key_agreement=False, encipher_only=False, decipher_only=False,
            ),
            critical=True,
        )
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.CLIENT_AUTH]), critical=False)
        .add_extension(
            x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), critical=False
        )
        .sign(ca_key, hashes.SHA256())
    )
    out.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    cn = csr.subject.get_attributes_for_oid(NameOID.COMMON_NAME)[0].value
    print(f"signed {cn}, valid until {not_after:%Y-%m-%d}, written to {out}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("init-ca")
    a.add_argument("--dir", type=Path, required=True)
    a.add_argument("--days", type=int, default=3650)
    b = sub.add_parser("host-key")
    b.add_argument("--dir", type=Path, required=True)
    b.add_argument("--cn", required=True)
    c = sub.add_parser("sign")
    c.add_argument("--ca-dir", type=Path, required=True)
    c.add_argument("--csr", type=Path, required=True)
    c.add_argument("--out", type=Path, required=True)
    c.add_argument("--days", type=int, default=365)
    args = ap.parse_args()
    if args.cmd == "init-ca":
        init_ca(args.dir, args.days)
    elif args.cmd == "host-key":
        host_key(args.dir, args.cn)
    else:
        sign(args.ca_dir, args.csr, args.out, args.days)


if __name__ == "__main__":
    main()
