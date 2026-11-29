//! A tiny PDF writer for the tests: objects in, a file with a valid cross-reference table out. Nothing here
//! is a general writer -- it writes exactly the shapes the tests need, byte for byte the same every time.

pub struct Builder {
    objects: Vec<(u32, Vec<u8>)>,
}

impl Builder {
    pub fn new() -> Self {
        Builder {
            objects: Vec::new(),
        }
    }

    pub fn object(&mut self, id: u32, body: &str) -> &mut Self {
        self.objects.push((id, body.as_bytes().to_vec()));
        self
    }

    pub fn stream(&mut self, id: u32, dict: &str, data: &[u8]) -> &mut Self {
        let mut body = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.objects.push((id, body));
        self
    }

    pub fn finish(&self, root: u32) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n".to_vec();
        let max = self.objects.iter().map(|(id, _)| *id).max().unwrap_or(0);
        let mut offsets = vec![0usize; max as usize + 1];
        for (id, body) in &self.objects {
            offsets[*id as usize] = out.len();
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", max + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for id in 1..=max {
            let at = offsets[id as usize];
            if at == 0 {
                out.extend_from_slice(b"0000000000 65535 f \n");
            } else {
                out.extend_from_slice(format!("{at:010} 00000 n \n").as_bytes());
            }
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                max + 1
            )
            .as_bytes(),
        );
        out
    }
}

/// One page, A4-ish (600 x 400 pt), whose content stream is `content`, with Helvetica as `/F1`.
pub fn page(content: &str) -> Vec<u8> {
    let mut b = Builder::new();
    b.object(1, "<< /Type /Catalog /Pages 2 0 R >>")
        .object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
        .object(
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        )
        .stream(4, "", content.as_bytes())
        .object(5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    b.finish(1)
}

/// A page like [`page`] that also has a 1 x 1 gray picture as `/Im1`, and a second font `/F2` whose
/// encoding names a glyph no table maps to a character (so the character is not knowable).
pub fn page_with_picture(content: &str) -> Vec<u8> {
    let mut b = Builder::new();
    b.object(1, "<< /Type /Catalog /Pages 2 0 R >>")
        .object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
        .object(
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> /XObject << /Im1 7 0 R >> >> >>",
        )
        .stream(4, "", content.as_bytes())
        .object(5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
        .object(
            6,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding /Differences [65 /g1234 /A /g5678] >> >>",
        )
        .stream(
            7,
            "/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8",
            &[128],
        );
    b.finish(1)
}
