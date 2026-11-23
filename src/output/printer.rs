use super::Style;
use super::style::{ATTRIBUTE_CHARACTER, DATASET_CHARACTER, GROUP_CHARACTER};
use crate::cmd::CommandError;
use crate::h5::{H5Object, H5Path};
use bumpalo::{
    Bump,
    collections::{String as BumpString, Vec as BumpVec},
};
use crossterm::{ExecutableCommand, QueueableCommand, execute, queue, style::Print};
use hdf5::{
    Location, LocationType,
    types::{CompoundType, FloatSize, IntSize, Reference, TypeDescriptor},
};
use std::fmt::{Display, Formatter};
use std::io::{Write, stderr, stdout};
use term_grid::{Direction, Filling, Grid, GridOptions};

#[derive(Clone, Copy, Debug)]
pub struct DTypeOptions {
    pub compact: bool,
    pub styled: bool,
}

impl Default for DTypeOptions {
    fn default() -> Self {
        Self {
            compact: true,
            styled: false,
        }
    }
}

pub struct Printer {
    style: Style,
}

impl Printer {
    pub fn new(stylize: bool) -> Self {
        Self {
            style: Style::new(stylize),
        }
    }

    pub fn println<T: Display>(&self, line: T) {
        println!("{line}");
    }

    pub fn print_grid<T: AsRef<str>>(&self, cells: Vec<T>) {
        let grid = Grid::new(
            cells,
            GridOptions {
                filling: Filling::Spaces(2),
                direction: Direction::TopToBottom,
                width: self.terminal_size().0 as usize,
            },
        );
        let _ = stdout().write_all(grid.to_string().as_bytes());
    }

    pub fn print_cmd_error(&self, error: &CommandError) {
        let mut stderr = stderr();
        match error {
            CommandError::Error(message) => {
                let _ = queue!(
                    stderr,
                    &self.style().error,
                    Print("Error: "),
                    Print(message),
                    self.style().reset(),
                    Print("\n"),
                );
            }
            CommandError::NoMessage => {}
            CommandError::Critical(message) => {
                let _ = queue!(
                    stderr,
                    &self.style().critical_error,
                    Print("CRITICAL ERROR: "),
                    &self.style().error,
                    Print(message),
                    self.style().reset(),
                    Print("\n"),
                );
            }
        }
        let _ = stderr.flush();
    }

    pub fn print_shell_error<M: Display>(&self, message: M) {
        let mut stderr = stderr();
        let _ = queue!(
            stderr,
            &self.style().error,
            Print(message),
            self.style().reset(),
            Print("\n"),
        );
        let _ = stderr.flush();
    }

    pub fn format_object_name<'alloc>(
        &self,
        name: &str,
        object: &H5Object,
        bump: &'alloc Bump,
    ) -> BumpString<'alloc> {
        let mut buffer = BumpVec::<u8>::new_in(bump);
        let (style, character) = match object {
            H5Object::Dataset(_) => (&self.style().dataset, DATASET_CHARACTER),
            H5Object::Group(_) => (&self.style().group, GROUP_CHARACTER),
            H5Object::Attribute(_) => (&self.style().attribute, ATTRIBUTE_CHARACTER),
        };
        let _ = execute!(buffer, style, Print(name), self.style().reset(),);
        if let Some(character) = character {
            let _ = execute!(buffer, Print(character));
        }
        BumpString::from_utf8(buffer).unwrap_or_else(|_| BumpString::new_in(bump))
    }

    pub fn format_location_name<'alloc>(
        &self,
        name: &str,
        location: &Location,
        bump: &'alloc Bump,
    ) -> BumpString<'alloc> {
        let mut buffer = BumpVec::<u8>::new_in(bump);
        let (style, character) = match location.loc_type() {
            Ok(LocationType::Dataset) => (&self.style().dataset, DATASET_CHARACTER),
            Ok(LocationType::Group) => (&self.style().group, GROUP_CHARACTER),
            _ => (&self.style.dataset, None),
        };
        let _ = execute!(buffer, style, Print(name), self.style().reset(),);
        if let Some(character) = character {
            let _ = execute!(buffer, Print(character));
        }
        BumpString::from_utf8(buffer).unwrap_or_else(|_| BumpString::new_in(bump))
    }

    pub fn format_location_path<'alloc>(
        &self,
        path: &H5Path,
        location: &Location,
        bump: &'alloc Bump,
    ) -> BumpString<'alloc> {
        let path = path.resolve();

        let mut buffer = BumpVec::<u8>::new_in(bump);
        let parent = path.parent();
        if !parent.as_raw().is_empty() {
            let _ = execute!(buffer, &self.style().group, Print(parent.as_raw()),);
            if !parent.as_raw().ends_with('/') {
                let _ = execute!(buffer, Print('/'));
            }
            let _ = execute!(buffer, self.style().reset(),);
        }
        let parent_str = BumpString::from_utf8(buffer).unwrap_or_else(|_| BumpString::new_in(bump));

        use std::fmt::Write;
        let mut out = BumpString::new_in(bump);
        let _ = write!(
            out,
            "{}{}",
            parent_str,
            self.format_location_name(path.name(), location, bump)
        );
        out
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    pub fn format_human_size_in<'alloc>(
        &self,
        size: u64,
        short: bool,
        bump: &'alloc Bump,
    ) -> BumpString<'alloc> {
        use std::fmt::Write;
        let mut out = BumpString::new_in(bump);

        let units = if short {
            &BYTE_UNITS_SHORT
        } else {
            &BYTE_UNITS_LONG
        };
        let mut size = size;
        for unit in units.iter() {
            if size < 1024 {
                let _ = write!(&mut out, "{size}{unit}");
                return out;
            }
            size /= 1024;
        }
        let _ = write!(&mut out, "{size}{}", units[units.len() - 1]);
        out
    }

    pub fn format_dtype<'alloc>(
        &self,
        type_descriptor: &TypeDescriptor,
        options: DTypeOptions,
        bump: &'alloc Bump,
    ) -> BumpString<'alloc> {
        self.format_dtype_impl(type_descriptor, options, bump)
            .map(|buffer| BumpString::from_utf8_lossy_in(&buffer, &bump))
            .unwrap_or_else(|_| BumpString::from_str_in("ERROR", bump))
    }

    fn format_dtype_impl<'alloc>(
        &'alloc self,
        type_descriptor: &TypeDescriptor,
        options: DTypeOptions,
        bump: &'alloc Bump,
    ) -> std::io::Result<BumpVec<'alloc, u8>> {
        let mut buffer = BumpVec::<u8>::new_in(bump);

        macro_rules! fmt {
            ($($arg:tt)*) => {{
                if options.styled { buffer.execute(&self.style().dtype)?; }
                buffer.execute(Print(bumpalo::format!(in bump, $($arg)*,)))?;
                if options.styled { buffer.execute(self.style().reset())?; }
                Ok(buffer)
            }};
        }

        match type_descriptor {
            TypeDescriptor::Integer(IntSize::U1) => fmt!("i8"),
            TypeDescriptor::Integer(IntSize::U2) => fmt!("i16"),
            TypeDescriptor::Integer(IntSize::U4) => fmt!("i32"),
            TypeDescriptor::Integer(IntSize::U8) => fmt!("i64"),
            TypeDescriptor::Unsigned(IntSize::U1) => fmt!("u8"),
            TypeDescriptor::Unsigned(IntSize::U2) => fmt!("u16"),
            TypeDescriptor::Unsigned(IntSize::U4) => fmt!("u32"),
            TypeDescriptor::Unsigned(IntSize::U8) => fmt!("u64"),
            TypeDescriptor::Float(FloatSize::U2) => fmt!("f16"),
            TypeDescriptor::Float(FloatSize::U4) => fmt!("f32"),
            TypeDescriptor::Float(FloatSize::U8) => fmt!("f64"),
            TypeDescriptor::Boolean => fmt!("bool"),
            TypeDescriptor::Enum(tp) => fmt!("enum ({})", tp.base_type()),
            TypeDescriptor::Compound(tp) => {
                self.format_dtype_compound(&mut buffer, tp, options, bump)?;
                Ok(buffer)
            }
            TypeDescriptor::FixedArray(tp, n) => {
                fmt!("[{}; {n}]", self.format_dtype(tp, options, bump))
            }
            TypeDescriptor::FixedAscii(n) => fmt!("ascii({n})"),
            TypeDescriptor::FixedUnicode(n) => fmt!("utf-8({n})"),
            TypeDescriptor::VarLenArray(tp) => {
                fmt!("[{}]", self.format_dtype(tp, options, bump))
            }
            TypeDescriptor::VarLenAscii => fmt!("ascii"),
            TypeDescriptor::VarLenUnicode => fmt!("utf-8"),
            TypeDescriptor::Reference(Reference::Object) => fmt!("ref (object)"),
            TypeDescriptor::Reference(Reference::Region) => fmt!("ref (region)"),
            TypeDescriptor::Reference(Reference::Std) => fmt!("ref"),
        }
    }

    fn format_dtype_compound(
        &self,
        buffer: &mut BumpVec<u8>,
        compound: &CompoundType,
        options: DTypeOptions,
        bump: &Bump,
    ) -> std::io::Result<()> {
        let mut fields = compound.fields.clone();
        fields.sort_by(|a, b| a.index.cmp(&b.index));

        buffer.execute(Print(if options.compact { "{" } else { "{\n" }))?;
        for (i, field) in fields.iter().enumerate() {
            let child_dtype = self.format_dtype(&field.ty, options, bump);
            if options.compact {
                buffer.execute(Print(child_dtype))?;
                if i + 1 != fields.len() {
                    buffer.execute(Print(", "))?;
                }
            } else {
                buffer
                    .execute(Print("  "))?
                    .execute(Print(&field.name))?
                    .execute(Print(": "))?
                    .execute(Print(child_dtype))?;
                if i + 1 != fields.len() {
                    buffer.execute(Print(",\n"))?;
                }
            }
        }
        buffer.execute(Print(if options.compact { "}" } else { ",\n}" }))?;
        Ok(())
    }

    pub fn queue_object_table<'q, Q: Write>(
        &self,
        queue: &'q mut Q,
        objects: &[(&str, &H5Object)],
        show_content: bool,
    ) -> std::io::Result<&'q mut Q> {
        super::table::queue_object_table(queue, objects, self, show_content)
    }

    pub fn queue_padding(&self, out: &mut impl Write, padding: usize) -> std::io::Result<()> {
        if padding > 0 {
            out.queue(Print(Padding(padding)))?;
        }
        Ok(())
    }

    pub fn terminal_size(&self) -> (u16, u16) {
        let inferred = crossterm::terminal::size().unwrap_or((48, 128));
        if let Ok(width) = std::env::var("COLUMNS") {
            if let Ok(int_width) = width.parse() {
                (int_width, inferred.1)
            } else {
                inferred
            }
        } else {
            inferred
        }
    }
}

const BYTE_UNITS_SHORT: [&str; 5] = ["B ", "Ki", "Mi", "Gi", "Ti"];
const BYTE_UNITS_LONG: [&str; 5] = ["B  ", "KiB", "MiB", "GiB", "TiB"];

const PADDING_BUFFER: &str = "                                    ";
struct Padding(usize);

impl Display for Padding {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(PADDING_BUFFER.get(0..self.0).unwrap_or(PADDING_BUFFER))
    }
}
