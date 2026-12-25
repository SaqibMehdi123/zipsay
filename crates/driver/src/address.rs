//! Addresses of cells in a spreadsheet, such as B12.

use std::fmt;

/// One cell. Both numbers begin at 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    pub column: u32,
    pub row: u32,
}

impl Address {
    /// Excel's last column is XFD.
    const COLUMNS: u32 = 16_384;
    const ROWS: u32 = 1_048_576;

    /// `None` if it isn't exactly one cell, or lies outside the sheet.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.find(|c: char| c.is_ascii_digit())?;
        let (letters, row) = text.split_at(digits);
        let fits = (1..=3).contains(&letters.len())
            && letters.bytes().all(|b| b.is_ascii_alphabetic())
            && row.len() <= 7
            && row.bytes().all(|b| b.is_ascii_digit())
            && !row.starts_with('0');
        if !fits {
            return None;
        }
        let column = letters.bytes().fold(0, |sum, letter| {
            sum * 26 + u32::from(letter.to_ascii_uppercase() - b'A') + 1
        });
        let row = row.parse().ok()?;
        (column <= Self::COLUMNS && row <= Self::ROWS).then_some(Self { column, row })
    }

    fn letters(self) -> String {
        let mut left = self.column;
        let mut letters = Vec::new();
        while left > 0 {
            left -= 1;
            letters.push(char::from(b'A' + (left % 26) as u8));
            left /= 26;
        }
        letters.iter().rev().collect()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.letters(), self.row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_comes_back_the_same() {
        for column in 1..=Address::COLUMNS {
            let address = Address { column, row: 7 };
            assert_eq!(Address::parse(&address.to_string()), Some(address));
        }
        let last = Address::parse("xfd1048576").expect("it's the last cell");
        assert_eq!((last.column, last.row), (16_384, 1_048_576));
        assert_eq!(last.to_string(), "XFD1048576");
        assert_eq!(Address::parse("AA10").map(|a| a.column), Some(27));
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "A",
            "7",
            "A0",
            "A01",
            "XFE1",
            "AAAA1",
            "A1048577",
            "A99999999",
            "$A$1",
            "A1:B2",
            "A1 ",
            " A1",
            "A1\n",
            "Budget",
            "R1C1",
            "Á1",
            "A1A",
            "-A1",
            "A-1",
            "A+1",
            "A１",
        ] {
            assert_eq!(Address::parse(text), None, "{text:?}");
        }
    }
}
