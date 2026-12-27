//! Pictures in H.264 without an encoder: bands of colour from edge to edge.
//!
//! The first block of each row holds its pixels as they are (I_PCM), and every other one
//! repeats the block to its left. So a picture of any size is a few kilobytes.

const PALETTE: [[u8; 3]; 6] =
    [[210, 90, 150], [170, 160, 60], [145, 55, 35], [105, 200, 220], [80, 90, 240], [45, 235, 120]];

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    free: u32,
}

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        for at in (0..count).rev() {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            self.free -= 1;
            *self.bytes.last_mut().unwrap() |= ((value >> at & 1) as u8) << self.free;
        }
    }

    /// The standard's ue(v); 0 is also se(0).
    fn ue(&mut self, value: u32) {
        let length = 32 - (value + 1).leading_zeros();
        self.put(0, length - 1);
        self.put(value + 1, length);
    }

    fn ues(&mut self, values: &[u32]) {
        values.iter().for_each(|v| self.ue(*v));
    }

    /// One unit of the stream, with what keeps its bytes from looking like the start of the next.
    fn unit(mut self, head: u8, out: &mut Vec<u8>) {
        self.put(1, 1);
        out.extend([0, 0, 0, 1, head]);
        let mut zeros = 0;
        for byte in self.bytes {
            if zeros == 2 && byte <= 3 {
                out.push(3);
                zeros = 0;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            out.push(byte);
        }
    }
}

/// Picture number `n`, which stands on its own. The bands move up by one row from each to the next.
pub fn picture(width: u32, height: u32, n: u32) -> Vec<u8> {
    let (columns, rows) = (width.div_ceil(16), height.div_ceil(16));
    let mut out = Vec::new();

    // Constrained baseline, level 5.1; pictures are shown in the order they come.
    let mut sizes = Bits::default();
    sizes.put(0x42_c0_33, 24);
    sizes.ues(&[0, 0, 2, 1]);
    sizes.put(0, 1);
    sizes.ues(&[columns - 1, rows - 1]);
    // Whole frames, 8x8 inference, and what of the last blocks is outside the picture.
    sizes.put(0b111, 3);
    sizes.ues(&[0, (columns * 16 - width) / 2, 0, (rows * 16 - height) / 2]);
    sizes.put(0, 1);
    sizes.unit(0x67, &mut out);

    let mut ways = Bits::default();
    ways.ues(&[0, 0]);
    ways.put(0, 2);
    ways.ues(&[0, 0, 0]);
    ways.put(0, 3);
    ways.ues(&[0, 0, 0]);
    // The smoothing of edges can be turned off.
    ways.put(0b100, 3);
    ways.unit(0x68, &mut out);

    let mut slice = Bits::default();
    slice.ues(&[0, 7, 0]);
    slice.put(0, 4);
    slice.ue(n % 2);
    slice.put(0, 2);
    slice.ues(&[0, 1]);
    for row in 0..rows {
        let [y, u, v] = PALETTE[((row + n) / 6) as usize % PALETTE.len()];
        slice.ue(25);
        slice.free = 0;
        slice.bytes.extend([y; 256]);
        slice.bytes.extend([u; 64]);
        slice.bytes.extend([v; 64]);
        for column in 1..columns {
            // As the block to its left, the colours too, and nothing to add to that. How "nothing"
            // is written depends on the block before: one of plain pixels counts as full.
            slice.ues(&[2, 1, 0]);
            if column == 1 {
                slice.put(0b000011, 6);
            } else {
                slice.put(1, 1);
            }
        }
    }
    slice.unit(0x65, &mut out);
    out
}
