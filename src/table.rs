//! Markdown table helpers: align the columns, move between cells with Tab
//! and Shift+Tab (a new row after the last cell), add and delete rows and
//! columns. A table is a run of lines that start with `|`.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// An edit of the table lines `first..=last`: their new text and where the
/// cursor goes (line, byte column).
#[derive(Debug, PartialEq)]
pub struct Edit {
    pub first: usize,
    pub last: usize,
    pub lines: Vec<String>,
    pub cursor: (usize, usize),
}

pub fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// The table around `line`: (first, last).
pub fn find(lines: &[String], line: usize) -> Option<(usize, usize)> {
    if !lines.get(line).is_some_and(|l| is_row(l)) {
        return None;
    }
    let mut a = line;
    while a > 0 && is_row(&lines[a - 1]) {
        a -= 1;
    }
    let mut b = line;
    while b + 1 < lines.len() && is_row(&lines[b + 1]) {
        b += 1;
    }
    Some((a, b))
}

/// The cells of a row (escaped `\|` stays inside a cell; `|` inside code
/// spans too).
pub fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut code = false;
    let mut prev = '\0';
    for c in t.chars() {
        if c == '`' {
            code = !code;
        }
        if c == '|' && prev != '\\' && !code {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
        prev = c;
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn sep_align(cell: &str) -> Option<Align> {
    let c = cell.trim();
    let inner = c.trim_start_matches(':').trim_end_matches(':');
    if inner.is_empty() || !inner.chars().all(|x| x == '-') {
        return None;
    }
    Some(match (c.starts_with(':'), c.ends_with(':')) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        _ => Align::None,
    })
}

fn is_sep(row: &[String]) -> bool {
    !row.is_empty() && row.iter().all(|c| sep_align(c).is_some())
}

fn width(s: &str) -> usize {
    s.chars().count()
}

struct Grid {
    rows: Vec<Vec<String>>,
    sep: Option<usize>,
    aligns: Vec<Align>,
}

fn parse(lines: &[String]) -> Grid {
    let mut rows: Vec<Vec<String>> = lines.iter().map(|l| cells(l)).collect();
    let sep = rows.iter().position(|r| is_sep(r));
    let n = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let mut aligns = vec![Align::None; n];
    if let Some(s) = sep {
        for (i, c) in rows[s].iter().enumerate() {
            aligns[i] = sep_align(c).unwrap_or(Align::None);
        }
    }
    for r in &mut rows {
        r.resize(n, String::new());
    }
    Grid { rows, sep, aligns }
}

fn render(g: &Grid) -> Vec<String> {
    let n = g.aligns.len();
    let mut w = vec![3usize; n];
    for (ri, r) in g.rows.iter().enumerate() {
        if Some(ri) == g.sep {
            continue;
        }
        for (i, c) in r.iter().enumerate() {
            w[i] = w[i].max(width(c));
        }
    }
    g.rows
        .iter()
        .enumerate()
        .map(|(ri, r)| {
            let mut s = String::from("|");
            for i in 0..n {
                if Some(ri) == g.sep {
                    let dashes = "-".repeat(w[i]);
                    let cell = match g.aligns[i] {
                        Align::None => dashes,
                        Align::Left => format!(":{}", &dashes[1..]),
                        Align::Right => format!("{}:", &dashes[1..]),
                        Align::Center => format!(":{}:", &dashes[2..]),
                    };
                    s.push_str(&format!(" {cell} |"));
                } else {
                    let c = &r[i];
                    let pad = w[i] - width(c);
                    let (l, rt) = match g.aligns[i] {
                        Align::Right => (pad, 0),
                        Align::Center => (pad / 2, pad - pad / 2),
                        _ => (0, pad),
                    };
                    s.push_str(&format!(" {}{c}{} |", " ".repeat(l), " ".repeat(rt)));
                }
            }
            s
        })
        .collect()
}

/// The cell index a byte column of a row falls in.
fn cell_at(line: &str, col: usize) -> usize {
    let start = line.len() - line.trim_start().len();
    let mut n = 0usize;
    let mut code = false;
    let mut prev = '\0';
    for (b, c) in line.char_indices() {
        if b >= col {
            break;
        }
        if c == '`' {
            code = !code;
        }
        if c == '|' && prev != '\\' && !code && b >= start {
            n += 1;
        }
        prev = c;
    }
    n.saturating_sub(1)
}

/// The byte column where the text of cell `i` starts in a rendered row.
fn cell_col(line: &str, i: usize) -> usize {
    let mut n = 0usize;
    for (b, c) in line.char_indices() {
        if c == '|' {
            if n == i {
                let rest = &line[b + 1..];
                let pad = rest.len() - rest.trim_start().len();
                // An empty cell: one space after the bar.
                return if rest.trim_start().starts_with('|') {
                    b + 2
                } else {
                    b + 1 + pad
                };
            }
            n += 1;
        }
    }
    line.len()
}

fn edit(first: usize, last: usize, g: &Grid, row: usize, cell: usize) -> Edit {
    let lines = render(g);
    let row = row.min(lines.len() - 1);
    let col = cell_col(&lines[row], cell.min(g.aligns.len() - 1));
    Edit {
        first,
        last,
        cursor: (first + row, col),
        lines,
    }
}

fn setup(lines: &[String], line: usize, col: usize) -> Option<(usize, usize, Grid, usize, usize)> {
    let (a, b) = find(lines, line)?;
    let g = parse(&lines[a..=b]);
    let cell = cell_at(&lines[line], col).min(g.aligns.len() - 1);
    Some((a, b, g, line - a, cell))
}

/// Align the table, the cursor staying in its cell.
pub fn format(lines: &[String], line: usize, col: usize) -> Option<Edit> {
    let (a, b, g, row, cell) = setup(lines, line, col)?;
    Some(edit(a, b, &g, row, cell))
}

/// Tab: the next cell (after the last cell a new row); Shift+Tab: the
/// previous one. The separator row is skipped.
pub fn next_cell(lines: &[String], line: usize, col: usize, back: bool) -> Option<Edit> {
    let (a, b, mut g, mut row, mut cell) = setup(lines, line, col)?;
    let n = g.aligns.len();
    loop {
        if back {
            if cell > 0 {
                cell -= 1;
            } else if row > 0 {
                row -= 1;
                cell = n - 1;
            } else {
                break;
            }
        } else if cell + 1 < n {
            cell += 1;
        } else if row + 1 < g.rows.len() {
            row += 1;
            cell = 0;
        } else {
            g.rows.push(vec![String::new(); n]);
            row += 1;
            cell = 0;
        }
        if Some(row) != g.sep {
            break;
        }
    }
    Some(edit(a, b, &g, row, cell))
}

pub fn add_row(lines: &[String], line: usize, col: usize) -> Option<Edit> {
    let (a, b, mut g, row, _) = setup(lines, line, col)?;
    let at = if Some(row) < g.sep {
        g.sep.unwrap_or(row) + 1
    } else {
        row + 1
    };
    let at = if Some(row) == g.sep { row + 1 } else { at };
    g.rows.insert(at, vec![String::new(); g.aligns.len()]);
    Some(edit(a, b, &g, at, 0))
}

pub fn delete_row(lines: &[String], line: usize, col: usize) -> Option<Edit> {
    let (a, b, mut g, row, cell) = setup(lines, line, col)?;
    if Some(row) == g.sep || g.rows.len() <= 2 || row == 0 {
        return Some(edit(a, b, &g, row, cell));
    }
    g.rows.remove(row);
    if let Some(s) = g.sep {
        if row < s {
            g.sep = Some(s - 1);
        }
    }
    let row = row.min(g.rows.len() - 1);
    Some(edit(a, b, &g, row, cell))
}

pub fn add_column(lines: &[String], line: usize, col: usize) -> Option<Edit> {
    let (a, b, mut g, row, cell) = setup(lines, line, col)?;
    let at = cell + 1;
    for (i, r) in g.rows.iter_mut().enumerate() {
        r.insert(
            at,
            if Some(i) == g.sep {
                "---".into()
            } else {
                String::new()
            },
        );
    }
    g.aligns.insert(at, Align::None);
    Some(edit(a, b, &g, row, at))
}

pub fn delete_column(lines: &[String], line: usize, col: usize) -> Option<Edit> {
    let (a, b, mut g, row, cell) = setup(lines, line, col)?;
    if g.aligns.len() <= 1 {
        return Some(edit(a, b, &g, row, cell));
    }
    for r in &mut g.rows {
        r.remove(cell);
    }
    g.aligns.remove(cell);
    Some(edit(a, b, &g, row, cell.min(g.aligns.len() - 1)))
}

/// A new table with `cols` columns and `rows` body rows.
pub fn new_table(cols: usize, rows: usize) -> String {
    let cols = cols.max(1);
    let head: Vec<String> = (1..=cols).map(|i| format!("Column {i}")).collect();
    let mut g = Grid {
        rows: vec![head, vec!["---".into(); cols]],
        sep: Some(1),
        aligns: vec![Align::None; cols],
    };
    for _ in 0..rows {
        g.rows.push(vec![String::new(); cols]);
    }
    render(&g).join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn formats_with_alignment() {
        let l = v("text\n|a|bb|c|\n|:-|:-:|-:|\n|long cell|x|1|\nafter");
        let e = format(&l, 1, 1).unwrap();
        assert_eq!((e.first, e.last), (1, 3));
        assert_eq!(
            e.lines,
            vec![
                "| a         | bb  |   c |",
                "| :-------- | :-: | --: |",
                "| long cell |  x  |   1 |",
            ]
        );
        assert_eq!(e.cursor, (1, 2));
    }

    #[test]
    fn tab_moves_and_adds_a_row() {
        let l = v("| a | b |\n| --- | --- |\n| 1 | 2 |");
        let e = next_cell(&l, 0, 2, false).unwrap();
        assert_eq!(e.cursor, (0, e.lines[0].find('b').unwrap()));
        // From the last header cell to the first body cell, past the
        // separator.
        let e = next_cell(&l, 0, 7, false).unwrap();
        assert_eq!(e.cursor.0, 2);
        // After the last cell: a new row.
        let last = l[2].len() - 2;
        let e = next_cell(&l, 2, last, false).unwrap();
        assert_eq!(e.lines.len(), 4);
        assert_eq!(e.lines[3], "|     |     |");
        assert_eq!(e.cursor, (3, 2));
        let e = next_cell(&l, 2, 2, true).unwrap();
        assert_eq!(e.cursor.0, 0);
    }

    #[test]
    fn rows_and_columns() {
        let l = v("| a | b |\n| --- | --- |\n| 1 | 2 |");
        let e = add_row(&l, 2, 2).unwrap();
        assert_eq!(e.lines.len(), 4);
        let e = add_row(&l, 0, 2).unwrap();
        assert_eq!(
            e.lines[2], "|     |     |",
            "a row added under the header goes below the separator"
        );
        let e = add_column(&l, 0, 2).unwrap();
        assert_eq!(e.lines[0], "| a   |     | b   |");
        assert_eq!(e.lines[1], "| --- | --- | --- |");
        let e = delete_column(&l, 0, 2).unwrap();
        assert_eq!(e.lines, vec!["| b   |", "| --- |", "| 2   |"]);
        let e = delete_row(&l, 2, 2).unwrap();
        assert_eq!(e.lines.len(), 2);
        assert_eq!(
            new_table(2, 1),
            "| Column 1 | Column 2 |\n| -------- | -------- |\n|          |          |"
        );
        assert_eq!(cells("| a \\| b | `x|y` |"), vec!["a \\| b", "`x|y`"]);
    }
}
