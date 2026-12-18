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
    /// Writes a vertical run within the surface. Hardware layouts may batch it.
    fn column(&mut self, x: usize, y: usize, gray: &[u8]) {
        for (offset, &value) in gray.iter().enumerate() {
            self.pixel(x, y + offset, value);
        }
    }
    /// Fills all pixels, including the text viewport margins.
    fn fill(&mut self, gray: u8) {
        for y in 0..self.height() {
            for x in 0..self.width() {
                self.pixel(x, y, gray);
            }
        }
    }
}
/// Text state owns both its cell storage and its output surface.
pub struct TextConsole<S, D> {
    cells: S,
    presenting: bool,
    surface: D,
    columns: usize,
    rows: usize,
    row: usize,
    column: usize,
    escape: u8,
    parameters: [usize; 8],
    parameter: usize,
    private: bool,
    reverse: bool,
    saved: (usize, usize),
    scroll_top: usize,
    scroll_bottom: usize,
    cursor_visible: bool,
    cursor_drawn: Option<(usize, usize)>,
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
            presenting: true,
            surface,
            columns,
            rows,
            row: 0,
            column: 0,
            escape: 0,
            parameters: [0; 8],
            parameter: 0,
            private: false,
            reverse: false,
            saved: (0, 0),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            cursor_visible: true,
            cursor_drawn: None,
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
    /// Stops surface writes while continuing to consume text and escape sequences.
    /// Callers serialize this with writers before granting framebuffer ownership.
    pub fn suspend(&mut self) {
        self.presenting = false;
    }
    /// Restores the retained text and cursor after another renderer used the surface.
    /// Repeated calls while already presenting do not redraw.
    pub fn resume(&mut self) {
        if self.presenting {
            return;
        }
        self.presenting = true;
        self.surface.fill(0);
        for row in 0..self.rows {
            for column in 0..self.columns {
                self.draw_cell(
                    row,
                    column,
                    self.cells.as_ref()[row * self.columns + column],
                );
            }
        }
        self.cursor_drawn = None;
        self.draw_cursor();
    }
    /// Whether text updates currently reach the output surface.
    pub fn is_presenting(&self) -> bool {
        self.presenting
    }
    /// Clears the complete surface to RGB zero, including padding pixels.
    pub fn clear(&mut self) {
        if self.presenting {
            self.surface.fill(0);
        }
        self.cells.as_mut().fill(b' ');
        self.row = 0;
        self.column = 0;
        self.escape = 0;
        self.reverse = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.cursor_visible = true;
        self.cursor_drawn = None;
    }
    pub fn write_bytes(&mut self, bytes: &[u8]) -> usize {
        if let Some((row, column)) = self.cursor_drawn.take() {
            self.draw_cell(
                row,
                column,
                self.cells.as_ref()[row * self.columns + column],
            );
        }
        for &byte in bytes {
            self.put(byte);
        }
        self.draw_cursor();
        bytes.len()
    }
    fn draw_cursor(&mut self) {
        if self.cursor_visible {
            let column = self.column.min(self.columns - 1);
            self.draw_cell(
                self.row,
                column,
                self.cells.as_ref()[self.row * self.columns + column] ^ 0x80,
            );
            self.cursor_drawn = Some((self.row, column));
        }
    }
    fn scroll(&mut self, down: bool, count: usize) {
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        let count = count.min(bottom - top + 1);
        for step in 0..=bottom - top {
            let row = if down { bottom - step } else { top + step };
            for column in 0..self.columns {
                let source = if down {
                    row.checked_sub(count).filter(|r| *r >= top)
                } else {
                    row.checked_add(count).filter(|r| *r <= bottom)
                };
                let byte = source.map_or(b' ', |r| self.cells.as_ref()[r * self.columns + column]);
                self.set_cell(row, column, byte);
            }
        }
    }
    fn newline(&mut self) {
        self.column = 0;
        self.linefeed();
    }
    fn linefeed(&mut self) {
        if self.row == self.scroll_bottom {
            self.scroll(false, 1);
        } else if self.row + 1 < self.rows {
            self.row += 1;
        }
    }
    fn set_cell(&mut self, row: usize, column: usize, byte: u8) {
        let index = row * self.columns + column;
        if self.cells.as_ref()[index] != byte {
            self.cells.as_mut()[index] = byte;
            self.draw_cell(row, column, byte);
        }
    }
    fn erase(&mut self, start: usize, end: usize) {
        for index in start..end.min(self.rows * self.columns) {
            self.set_cell(index / self.columns, index % self.columns, b' ');
        }
    }
    fn csi(&mut self, command: u8) {
        let value = self.parameters[0];
        let count = value.max(1);
        if self.private {
            if self.parameters[0] == 25 {
                match command {
                    b'h' => self.cursor_visible = true,
                    b'l' => self.cursor_visible = false,
                    _ => {}
                }
            }
            return;
        }
        self.column = self.column.min(self.columns - 1);
        match command {
            b'A' => self.row = self.row.saturating_sub(count),
            b'B' | b'e' => self.row = self.row.saturating_add(count).min(self.rows - 1),
            b'C' | b'a' => self.column = self.column.saturating_add(count).min(self.columns - 1),
            b'D' => self.column = self.column.saturating_sub(count),
            b'G' | b'`' => self.column = count.saturating_sub(1).min(self.columns - 1),
            b'd' => self.row = count.saturating_sub(1).min(self.rows - 1),
            b'H' | b'f' => {
                self.row = count.saturating_sub(1).min(self.rows - 1);
                self.column = self.parameters[1]
                    .max(1)
                    .saturating_sub(1)
                    .min(self.columns - 1);
            }
            b'J' => {
                let cursor = self.row * self.columns + self.column;
                match value {
                    0 => self.erase(cursor, self.rows * self.columns),
                    1 => self.erase(0, cursor + 1),
                    2 | 3 => self.erase(0, self.rows * self.columns),
                    _ => {}
                }
            }
            b'K' => {
                let start = self.row * self.columns;
                match value {
                    0 => self.erase(start + self.column, start + self.columns),
                    1 => self.erase(start, start + self.column + 1),
                    2 => self.erase(start, start + self.columns),
                    _ => {}
                }
            }
            b'm' => {
                for &parameter in &self.parameters[..=self.parameter] {
                    match parameter {
                        0 | 27 => self.reverse = false,
                        7 => self.reverse = true,
                        _ => {}
                    }
                }
            }
            b'r' => {
                let top = count.saturating_sub(1).min(self.rows - 1);
                let bottom = if self.parameters[1] == 0 {
                    self.rows - 1
                } else {
                    self.parameters[1].saturating_sub(1).min(self.rows - 1)
                };
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.row = 0;
                    self.column = 0;
                }
            }
            b'S' => self.scroll(false, count),
            b'T' => self.scroll(true, count),
            b'L' | b'M' if self.row >= self.scroll_top && self.row <= self.scroll_bottom => {
                let top = self.scroll_top;
                self.scroll_top = self.row;
                self.scroll(command == b'L', count);
                self.scroll_top = top;
            }
            b'P' | b'@' => {
                let count = count.min(self.columns - self.column);
                for step in 0..self.columns - self.column {
                    let column = if command == b'@' {
                        self.columns - 1 - step
                    } else {
                        self.column + step
                    };
                    let source = if command == b'@' {
                        column.checked_sub(count).filter(|c| *c >= self.column)
                    } else {
                        column.checked_add(count).filter(|c| *c < self.columns)
                    };
                    let byte =
                        source.map_or(b' ', |c| self.cells.as_ref()[self.row * self.columns + c]);
                    self.set_cell(self.row, column, byte);
                }
            }
            b'X' => {
                let start = self.row * self.columns + self.column;
                self.erase(start, start + count.min(self.columns - self.column));
            }
            b's' => self.saved = (self.row, self.column),
            b'u' => {
                self.row = self.saved.0;
                self.column = self.saved.1;
            }
            _ => {}
        }
    }
    fn draw_cell(&mut self, row: usize, column: usize, byte: u8) {
        if !self.presenting {
            return;
        }
        let padding = (self.surface.width() - self.columns * CELL_WIDTH) / 2;
        for (x, bits) in font::glyph(byte & 0x7f)
            .into_iter()
            .chain(core::iter::once(0))
            .enumerate()
        {
            let gray = core::array::from_fn::<_, CELL_HEIGHT, _>(|y| {
                if (bits & (1 << y) != 0) ^ (byte & 0x80 != 0) {
                    255
                } else {
                    0
                }
            });
            self.surface
                .column(padding + column * CELL_WIDTH + x, row * CELL_HEIGHT, &gray);
        }
    }
    fn put(&mut self, byte: u8) {
        if self.escape == 3 {
            if byte == 7 {
                self.escape = 0;
            } else if byte == 0x1b {
                self.escape = 4;
            }
            return;
        }
        if self.escape == 4 {
            self.escape = if byte == b'\\' { 0 } else { 3 };
            return;
        }
        if self.escape == 5 {
            self.escape = 0;
            return;
        } // ESC ( charset
        if self.escape == 1 {
            self.escape = 0;
            match byte {
                b'[' => {
                    self.escape = 2;
                    self.parameters = [0; 8];
                    self.parameter = 0;
                    self.private = false;
                }
                b']' => self.escape = 3,
                b'(' | b')' => self.escape = 5,
                b'7' => self.saved = (self.row, self.column),
                b'8' => {
                    self.row = self.saved.0;
                    self.column = self.saved.1;
                }
                b'M' => {
                    if self.row == self.scroll_top {
                        self.scroll(true, 1);
                    } else {
                        self.row = self.row.saturating_sub(1);
                    }
                }
                b'D' => self.linefeed(),
                b'E' => self.newline(),
                b'c' => self.clear(),
                _ => {}
            }
            return;
        }
        if self.escape == 2 {
            match byte {
                b'0'..=b'9' => {
                    let parameter = &mut self.parameters[self.parameter];
                    *parameter = parameter
                        .saturating_mul(10)
                        .saturating_add((byte - b'0') as usize);
                }
                b';' if self.parameter < 7 => self.parameter += 1,
                b'?' => self.private = true,
                0x40..=0x7e => {
                    self.escape = 0;
                    self.csi(byte);
                }
                _ => {}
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
            8 => {
                self.column = self.column.saturating_sub(1);
                return;
            }
            9 => {
                self.column = ((self.column / 8 + 1) * 8).min(self.columns);
                return;
            }
            0..=31 | 127 => return,
            _ => {}
        }
        if self.column == self.columns {
            self.newline();
        }
        let byte = if byte.is_ascii() { byte } else { b'?' };
        let byte = byte | if self.reverse { 0x80 } else { 0 };
        self.set_cell(self.row, self.column, byte);
        self.column += 1;
    }
}
