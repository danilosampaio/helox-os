//! Information elements: the tagged fields at the end of management frames.

/// Identifiers of the elements this crate looks at.
pub mod element_id {
    /// SSID.
    pub const SSID: u8 = 0;
    /// Supported Rates (up to 8 rates).
    pub const SUPPORTED_RATES: u8 = 1;
    /// DS Parameter Set (current channel, 2.4 GHz).
    pub const DS_PARAMS: u8 = 3;
    /// Traffic Indication Map.
    pub const TIM: u8 = 5;
    /// Country.
    pub const COUNTRY: u8 = 7;
    /// HT Capabilities.
    pub const HT_CAPABILITIES: u8 = 45;
    /// RSN (WPA2/WPA3 security parameters).
    pub const RSN: u8 = 48;
    /// Extended Supported Rates.
    pub const EXT_SUPPORTED_RATES: u8 = 50;
    /// HT Operation.
    pub const HT_OPERATION: u8 = 61;
    /// VHT Capabilities.
    pub const VHT_CAPABILITIES: u8 = 191;
    /// Vendor specific.
    pub const VENDOR: u8 = 221;
    /// Element ID Extension: the first body byte is an extended identifier.
    pub const EXTENSION: u8 = 255;
    /// Extended identifier of HE Capabilities (inside element 255).
    pub const EXT_HE_CAPABILITIES: u8 = 35;
}

/// One information element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Element<'a> {
    /// Element identifier.
    pub id: u8,
    /// Extended identifier, for elements with identifier 255 that have at
    /// least one body byte.
    pub ext_id: Option<u8>,
    /// Element body: without the 2-byte header and, for extension elements,
    /// without the extended identifier.
    pub data: &'a [u8],
    /// The whole element including its 2-byte header.
    pub raw: &'a [u8],
}

impl Element<'_> {
    /// True for a vendor specific element with the given OUI and type byte.
    pub fn is_vendor(&self, oui: [u8; 3], vendor_type: u8) -> bool {
        self.id == element_id::VENDOR
            && self.data.get(..3) == Some(oui.as_slice())
            && self.data.get(3) == Some(&vendor_type)
    }
}

/// Iterator over the information elements in a byte slice.
///
/// Iteration stops at the first element whose declared length runs past the
/// end of the slice; [`Elements::remainder`] then holds the bytes that were
/// not consumed.
#[derive(Debug, Clone)]
pub struct Elements<'a> {
    rest: &'a [u8],
}

impl<'a> Elements<'a> {
    /// Iterates over `buf`, which must start at an element header.
    pub fn new(buf: &'a [u8]) -> Self {
        Elements { rest: buf }
    }

    /// The bytes not yet returned. Not empty after the iterator has finished
    /// means the element list was truncated or has trailing garbage.
    pub fn remainder(&self) -> &'a [u8] {
        self.rest
    }
}

impl<'a> Iterator for Elements<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Element<'a>> {
        let id = *self.rest.first()?;
        let end = 2 + usize::from(*self.rest.get(1)?);
        let raw = self.rest.get(..end)?;
        let body = raw.get(2..)?;
        self.rest = self.rest.get(end..)?;
        let (ext_id, data) = match body.split_first() {
            Some((ext_id, data)) if id == element_id::EXTENSION => (Some(*ext_id), data),
            _ => (None, body),
        };
        Some(Element {
            id,
            ext_id,
            data,
            raw,
        })
    }
}

impl std::iter::FusedIterator for Elements<'_> {}
