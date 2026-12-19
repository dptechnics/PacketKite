# PacketKite acceptance fixtures

These are test inputs, not an installed application. Work on disposable copies. For automated tests, bind a loopback service on an ephemeral port, substituting it identically in input and expected output. No public API or account is required.

| File | Expected behavior |
| --- | --- |
| postman/roundtrip.json | Start with Lab → Devices → List devices. Preserve CRLF, both tag query values, disabled header, saved example, unknown fields and the sibling script. Do not execute the script. |
| postman/expected-after-edit.json | Byte-exact target after replacing X-Device value walter-01 with walter-02 and saving. No other changes. |
| postman/mixed.json | Postman v2.1 plus proposed PacketKite extension. Inspect the saved binary message without connecting. The host placeholder is intentionally unbound. |
| postman/cbor.json | Posting the embedded data to an echo service must send the 14 bytes of binary/telemetry.cbor. |
| binary/telemetry.cbor | Integer keys 1, 2 and 3. Values 3300, half-precision 22.5 and byte string 00 FF 80. The second value spans bytes 6–8 inclusive. |
| binary/read-devices.bin | 19-byte gateway fixture. Read, request, devices, jwt, zero separator and empty JSON object. See §§2.31–2.32 and §4. |
| openapi/with-extension.yaml | Preserve the comment, x-vendor and all standard fields. Remove only x-packetkite on clean export. |
| openapi/clean.yaml | Exact expected clean export for this block-style fixture. Also use it to test a read-only inspection or the first insertion of an extension. |
| openapi/with-extension.json | Equivalent document for JSON testing. For automation substitute 3.0.4 or 3.2.1 in the openapi version field to exercise the other supported versions. |
| updates/cases.json | Synthetic decision inputs, not executable release manifests. Mock the clock and transport. Never accept a string such as valid as real signature evidence. Test signature verification separately with test keys. |

## M5 update checks

Run a fake release service with requests counted per primary process. Delay a reply until a local GET has completed. Check the first window accepts input immediately, the metadata request carries no credentials or user identifiers, and a second invocation creates no second automatic lookup. Try a security release, bad TLS, invalid signature, expired manifest, excessive length and a disconnected network. Help → Check for updates should expose failures and retry manually. Never install anything during these tests.
