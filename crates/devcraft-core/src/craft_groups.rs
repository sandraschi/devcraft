//! Which domain each of our own craft checkouts belongs to, for the tabs of the
//! My Crafts page. A checkout listed nowhere here is shown as ungrouped, never
//! hidden: add a new repo to one group.

/// Tab title and its checkouts, in tab order.
pub const GROUPS: [(&str, &[&str]); 9] = [
    (
        "Business",
        &[
            "assetcraft",
            "billcraft",
            "buchcraft",
            "contractcraft",
            "dealcraft",
            "deskcraft",
            "formcraft",
            "gaincraft",
            "helmcraft",
            "hirecraft",
            "setupcraft",
            "smbcraft",
            "spendcraft",
            "stockcraft",
            "taskcraft",
            "teamcraft",
        ],
    ),
    (
        "Shops",
        &[
            "amazonshopcraft",
            "digitalshopcraft",
            "rentalshopcraft",
            "shopcraft",
            "subshopcraft",
            "ticketshopcraft",
            "webshopcraft",
            "wholesalecraft",
        ],
    ),
    (
        "Robotics and electronics",
        &[
            "boardcraft",
            "homecraft",
            "logiccraft",
            "robotcraft",
            "sdrcraft",
        ],
    ),
    (
        "Maker and 3D",
        &[
            "crochetcraft",
            "makercraft",
            "modcraft",
            "patterncraft",
            "shadercraft",
            "splatcraft",
            "xrcraft",
        ],
    ),
    (
        "Media and music",
        &[
            "bookcraft",
            "celcraft",
            "djcraft",
            "gamecraft",
            "magpiecraft",
            "organcraft",
            "speechcraft",
            "studiocraft",
            "synthcraft",
            "writercraft",
        ],
    ),
    (
        "AI and agents",
        &[
            "agtravelcraft",
            "aicraft",
            "appcraft",
            "auditcraft",
            "codercraft",
            "dshcraft",
            "moltcraft",
            "rsicraft",
            "sanctuarycraft",
            "sleepcraft",
            "springboardcraft",
        ],
    ),
    (
        "Developer and system",
        &[
            "ahkcraft",
            "craft-deck",
            "craft-sandbox-vbox",
            "craftcraft",
            "databasecraft",
            "devcraft",
            "diagramcraft",
            "packetcraft",
            "provisioncraft",
            "regexcraft",
            "reversecraft",
            "tethercraft",
            "vmcraft",
            "wikicraft",
            "wincraft",
        ],
    ),
    (
        "Science and thinking",
        &[
            "chronocraft",
            "giscraft",
            "graphcraft",
            "philosophercraft",
            "proofcraft",
        ],
    ),
    (
        "Life and leisure",
        &[
            "bridgeclubcraft",
            "commscraft",
            "culturecraft",
            "horsecraft",
            "kittycraft",
            "lenscraft",
            "lifeboatcraft",
            "moneycraft",
            "puppycraft",
            "sportscraft",
            "travelcraft",
        ],
    ),
];

/// Checkouts left out of the tabs on purpose, with the reason.
pub const LEFT_OUT: [(&str, &str); 11] = [
    ("containercraft", "archived"),
    ("craft-biz", "library"),
    ("doccraft", "archived"),
    ("filecraft", "archived"),
    ("gitcraft", "archived"),
    ("lookcraft", "retired"),
    ("mathcraft", "docs only"),
    ("musiccraft", "docs only"),
    ("on-metacraft", "docs only"),
    ("revecraft", "archived"),
    ("smallvideocraft", "archived"),
];

/// The tab of a checkout, else why it has none, else `ungrouped`.
pub fn label(name: &str) -> &'static str {
    GROUPS
        .iter()
        .find(|(_, names)| names.contains(&name))
        .map(|(title, _)| *title)
        .or_else(|| {
            LEFT_OUT
                .iter()
                .find(|(left, _)| *left == name)
                .map(|(_, why)| *why)
        })
        .unwrap_or("ungrouped")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_checkout_is_listed_twice() {
        let mut names: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, names)| names.iter().copied())
            .chain(LEFT_OUT.iter().map(|(name, _)| *name))
            .collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total);
    }

    #[test]
    fn a_new_checkout_reads_ungrouped() {
        assert_eq!(label("robotcraft"), "Robotics and electronics");
        assert_eq!(label("gitcraft"), "archived");
        assert_eq!(label("brandnewcraft"), "ungrouped");
    }
}
