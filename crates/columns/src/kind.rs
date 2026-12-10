//! All 40 column types in monday's schema (`enum ColumnType`, API version 2026-10).
//! A test checks this list against research/schema-2026-10.graphql.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnKind {
    AutoNumber,
    BoardRelation,
    Button,
    Checkbox,
    ColorPicker,
    Country,
    CreationLog,
    Date,
    Dependency,
    Doc,
    Dropdown,
    Email,
    File,
    Formula,
    Group,
    Hour,
    Integration,
    ItemAssignees,
    ItemId,
    LastUpdated,
    Link,
    Location,
    LongText,
    Mirror,
    Numbers,
    People,
    Phone,
    Progress,
    Rating,
    Status,
    Tags,
    Team,
    Text,
    Timeline,
    TimeTracking,
    Vote,
    Week,
    WorldClock,
    Unsupported,
    Name,
    Person,
    DirectDoc,
    Subtasks,
}

impl ColumnKind {
    pub const ALL: [(&'static str, ColumnKind); 43] = [
        ("auto_number", Self::AutoNumber),
        ("board_relation", Self::BoardRelation),
        ("button", Self::Button),
        ("checkbox", Self::Checkbox),
        ("color_picker", Self::ColorPicker),
        ("country", Self::Country),
        ("creation_log", Self::CreationLog),
        ("date", Self::Date),
        ("dependency", Self::Dependency),
        ("doc", Self::Doc),
        ("dropdown", Self::Dropdown),
        ("email", Self::Email),
        ("file", Self::File),
        ("formula", Self::Formula),
        ("group", Self::Group),
        ("hour", Self::Hour),
        ("integration", Self::Integration),
        ("item_assignees", Self::ItemAssignees),
        ("item_id", Self::ItemId),
        ("last_updated", Self::LastUpdated),
        ("link", Self::Link),
        ("location", Self::Location),
        ("long_text", Self::LongText),
        ("mirror", Self::Mirror),
        ("numbers", Self::Numbers),
        ("people", Self::People),
        ("phone", Self::Phone),
        ("progress", Self::Progress),
        ("rating", Self::Rating),
        ("status", Self::Status),
        ("tags", Self::Tags),
        ("team", Self::Team),
        ("text", Self::Text),
        ("timeline", Self::Timeline),
        ("time_tracking", Self::TimeTracking),
        ("vote", Self::Vote),
        ("week", Self::Week),
        ("world_clock", Self::WorldClock),
        ("unsupported", Self::Unsupported),
        ("name", Self::Name),
        ("person", Self::Person),
        ("direct_doc", Self::DirectDoc),
        ("subtasks", Self::Subtasks),
    ];

    /// monday's type name → kind. Unknown names (new types monday adds) become `Unsupported`.
    pub fn from_api(name: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, k)| *k)
            .unwrap_or(Self::Unsupported)
    }

    pub fn api_name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(n, _)| *n)
            .unwrap_or("unsupported")
    }

    /// monday computes these on the server; only `display_value` carries their content.
    pub fn uses_display_value(self) -> bool {
        matches!(
            self,
            Self::Mirror | Self::Formula | Self::BoardRelation | Self::Dependency
        )
    }

    /// Default column width in the board table, in pixels.
    pub fn default_width(self) -> f32 {
        use ColumnKind::*;
        match self {
            Name => 360.0,
            LongText | Text | Link | Email | Mirror | BoardRelation | Formula | Dependency => 200.0,
            People | Person | Status | Dropdown | Tags | Timeline | Location => 140.0,
            Checkbox | Rating | Hour | Vote | ItemId | AutoNumber => 80.0,
            _ => 120.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_every_type_in_the_schema() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../research/schema-2026-10.graphql"
        );
        let sdl = std::fs::read_to_string(path).expect("read schema");
        let start = sdl.find("enum ColumnType {").expect("ColumnType enum");
        let body = &sdl[start..start + sdl[start..].find('}').unwrap()];
        let names: Vec<&str> = body
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with('"')
                    && l.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            })
            .collect();
        assert!(names.len() >= 40, "found {} types", names.len());
        for name in names {
            let kind = ColumnKind::from_api(name);
            assert!(
                name == "unsupported" || kind != ColumnKind::Unsupported,
                "no ColumnKind for `{name}`"
            );
            assert_eq!(kind.api_name(), name);
        }
    }
}
