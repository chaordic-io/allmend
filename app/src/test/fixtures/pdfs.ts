// SPDX-License-Identifier: AGPL-3.0-or-later
// Test fixtures: small PDFs written object by object, with a correct cross-reference table, so a
// test states exactly what is in the file. Test-only.

/** A PDF of the given objects (1-based, object 1 the catalog). */
function pdf(objects: readonly string[]): Uint8Array {
  let out = "%PDF-1.7\n";
  const offsets: number[] = [];
  objects.forEach((body, i) => {
    offsets.push(out.length);
    out += `${String(i + 1)} 0 obj\n${body}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${String(objects.length + 1)}\n0000000000 65535 f \n`;
  for (const at of offsets) out += `${String(at).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${String(objects.length + 1)} /Root 1 0 R >>\nstartxref\n${String(xref)}\n%%EOF\n`;
  return new TextEncoder().encode(out);
}

const box = (stream: string) => `<< /Length ${String(stream.length)} >>\nstream\n${stream}\nendstream`;

/** Pages that each draw a filled rectangle, nothing else. */
export function plainPdf(pages: number): Uint8Array {
  const kids = Array.from({ length: pages }, (_, i) => `${String(3 + i * 2)} 0 R`).join(" ");
  const objects = ["<< /Type /Catalog /Pages 2 0 R >>", `<< /Type /Pages /Kids [${kids}] /Count ${String(pages)} >>`];
  for (let i = 0; i < pages; i += 1) {
    objects.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents ${String(4 + i * 2)} 0 R >>`);
    objects.push(box("0 0 1 rg 10 10 50 50 re f"));
  }
  return pdf(objects);
}

/** Pages with text in Helvetica, one line each (R-3.2.48: PDF text in search). */
export function textPdf(lines: readonly string[]): Uint8Array {
  const n = lines.length;
  const font = 3 + 2 * n;
  const kids = Array.from({ length: n }, (_, i) => `${String(3 + i * 2)} 0 R`).join(" ");
  const objects = ["<< /Type /Catalog /Pages 2 0 R >>", `<< /Type /Pages /Kids [${kids}] /Count ${String(n)} >>`];
  lines.forEach((line, i) => {
    objects.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 ${String(font)} 0 R >> >> /Contents ${String(4 + i * 2)} 0 R >>`);
    objects.push(box(`BT /F1 12 Tf 72 760 Td (${line}) Tj ET`));
  });
  objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
  return pdf(objects);
}

/** The marker a script in the hostile fixture would set if anything ran it. */
export const PWNED = "__pdfPwned";

/**
 * A hostile PDF: JavaScript on open, on the page and behind a link, a launch action, a form field
 * with a calculate script, and a font matrix carrying script text (the CVE-2024-4367 pattern).
 */
export function hostilePdf(): Uint8Array {
  const js = `globalThis.${PWNED}=1; app.alert('pwned');`;
  return pdf([
    `<< /Type /Catalog /Pages 2 0 R /OpenAction 5 0 R /Names << /JavaScript << /Names [(boot) 5 0 R] >> >> /AcroForm << /Fields [7 0 R] >> >>`,
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Annots [6 0 R 7 0 R] /AA << /O 5 0 R >> /Resources << /Font << /F1 8 0 R >> >> >>`,
    box("BT /F1 12 Tf 10 50 Td (Hello) Tj ET"),
    `<< /S /JavaScript /JS (${js}) >>`,
    `<< /Type /Annot /Subtype /Link /Rect [0 0 200 100] /A << /S /Launch /F (calc.exe) >> /AA << /E 5 0 R >> >>`,
    `<< /Type /Annot /Subtype /Widget /FT /Tx /T (total) /Rect [0 0 50 20] /AA << /C 5 0 R /K 5 0 R >> >>`,
    `<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /FontMatrix [0.001 0 0 0.001 0 (1\\); globalThis.${PWNED}=2; //)] >>`,
  ]);
}
