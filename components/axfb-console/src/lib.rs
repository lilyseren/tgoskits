#![no_std]
//! Shared text rendering for early firmware and runtime framebuffer consoles.
mod font;
const CELL_WIDTH: usize = 6;
const CELL_HEIGHT: usize = 8;
/// Owned pixel storage. Implementations validate their memory before creation.
pub trait Surface {
    fn width(&self) -> usize;
    fn height(&self) -> usize;
    /// `x` and `y` are strictly within the reported surface geometry.
    fn pixel(&mut self, x: usize, y: usize, gray: u8);
}
/// Text state owns both its cell storage and its output surface.
pub struct TextConsole<S, D> {
    cells: S,
    surface: D,
    columns: usize,
    rows: usize,
    row: usize,
    column: usize,
    escape: u8,
}
impl<S: AsRef<[u8]> + AsMut<[u8]>, D: Surface> TextConsole<S, D> {
    pub fn new(mut cells: S, surface: D) -> Option<Self> {
        let columns = surface.width() / CELL_WIDTH;
        let rows = surface.height() / CELL_HEIGHT;
        if columns == 0 || rows == 0 || cells.as_ref().len() != columns.checked_mul(rows)? {
            return None;
        }
        cells.as_mut().fill(b' ');
        Some(Self {
            cells,
            surface,
            columns,
            rows,
            row: 0,
            column: 0,
            escape: 0,
        })
    }
    pub fn surface(&self) -> &D {
        &self.surface
    }
    pub fn columns(&self) -> usize {
        self.columns
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    /// Clears the complete surface to RGB zero, including padding pixels.
    pub fn clear(&mut self) {
        for y in 0..self.surface.height() {
            for x in 0..self.surface.width() {
                self.surface.pixel(x, y, 0);
            }
        }
        self.cells.as_mut().fill(b' ');
        self.row = 0;
        self.column = 0;
        self.escape = 0;
    }
    pub fn write_bytes(&mut self, bytes: &[u8]) -> usize {
        for &byte in bytes {
            self.put(byte);
        }
        bytes.len()
    }
    fn clear_row(&mut self, row: usize) {
        self.cells.as_mut()[row * self.columns..(row + 1) * self.columns].fill(b' ');
        for y in row * CELL_HEIGHT..(row + 1) * CELL_HEIGHT {
            for x in 0..self.surface.width() {
                self.surface.pixel(x, y, 0);
            }
        }
    }
    fn newline(&mut self) {
        self.column = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
            self.clear_row(self.row);
        } else {
            for row in 0..self.rows - 1 {
                for column in 0..self.columns {
                    let index = row * self.columns + column;
                    let byte = self.cells.as_ref()[index + self.columns];
                    if self.cells.as_ref()[index] != byte {
                        self.cells.as_mut()[index] = byte;
                        self.draw_cell(row, column, byte);
                    }
                }
            }
            self.clear_row(self.rows - 1);
        }
    }
    fn draw_cell(&mut self, row: usize, column: usize, byte: u8) {
        let padding = (self.surface.width() - self.columns * CELL_WIDTH) / 2;
        for (x, bits) in font::glyph(byte)
            .into_iter()
            .chain(core::iter::once(0))
            .enumerate()
        {
            for y in 0..CELL_HEIGHT {
                self.surface.pixel(
                    padding + column * CELL_WIDTH + x,
                    row * CELL_HEIGHT + y,
                    if bits & (1 << y) != 0 { 220 } else { 0 },
                );
            }
        }
    }
    fn put(&mut self, byte: u8) {
        if self.escape == 1 {
            self.escape = if byte == b'[' { 2 } else { 0 };
            return;
        }
        if self.escape == 2 {
            if (0x40..=0x7e).contains(&byte) {
                self.escape = 0;
            }
            return;
        }
        match byte {
            0x1b => {
                self.escape = 1;
                return;
            }
            b'\r' => {
                self.column = 0;
                return;
            }
            b'\n' => {
                self.newline();
                return;
            }
            0..=31 | 127 => return,
            _ => {}
        }
        if self.column == self.columns {
            self.newline();
        }
        self.cells.as_mut()[self.row * self.columns + self.column] = byte;
        self.draw_cell(self.row, self.column, byte);
        self.column += 1;
    }
}
