---
title: Desktop app on Linux, macOS and Windows
date: 2026-11-25
kind: product
decided-by: people
people: [product-owner]
area: [platform]
spec: ["4", "5"]
tests: []
superseded-by:
---

## Trigger

The product owner: "Also, desktop app should be possible to run on Linux (current platform), MacOS or Windows."

## Decision

The desktop app is a first-class target on Linux, macOS and Windows. Consequences for the format: file paths must be portable across all three (no Windows-reserved characters or names, no paths differing only in case, NFC-normalised UTF-8), and the app writes LF line endings while accepting CRLF.

## Alternatives turned down

- **macOS and Windows first, Linux later:** Linux is the product owner's own platform
