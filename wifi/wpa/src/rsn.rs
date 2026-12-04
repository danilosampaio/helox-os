//! The RSN element (IEEE 802.11-2020 9.4.2.24): building ours and judging an
//! access point's.

use crate::util::Reader;
use crate::Error;

const RSN_ELEMENT_ID: u8 = 48;
const SUITE_TKIP: [u8; 4] = [0x00, 0x0f, 0xac, 2];
const SUITE_CCMP: [u8; 4] = [0x00, 0x0f, 0xac, 4];
const AKM_PSK: [u8; 4] = [0x00, 0x0f, 0xac, 2];
/// RSN capabilities bit 6: management frame protection required.
const CAPABILITY_MFP_REQUIRED: u16 = 0x0040;

/// The cipher an access point uses for broadcast and multicast frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupCipher {
    /// CCMP-128 (00-0F-AC:4). The only group cipher this crate can complete a
    /// handshake with.
    Ccmp,
    /// TKIP (00-0F-AC:2): a mixed WPA/WPA2 network. Not supported by
    /// [`Supplicant`](crate::Supplicant).
    Tkip,
    /// Any other suite selector (OUI followed by the suite type), for example
    /// GCMP-256. Not supported.
    Other([u8; 4]),
}

/// Builds the RSN element to put in the association request of a
/// WPA2-PSK/CCMP connection, 2-byte element header included: version 1, group
/// cipher CCMP-128, one pairwise cipher CCMP-128, one AKM suite PSK
/// (00-0F-AC:2), RSN capabilities 0.
///
/// Pass the same bytes to [`Supplicant::new`](crate::Supplicant::new) as
/// `own_rsn_ie`: the access point compares the element in the association
/// request with the one in handshake message 2.
///
/// Because the group cipher is fixed to CCMP, use this only when
/// [`ap_group_cipher`] returned [`GroupCipher::Ccmp`].
pub fn build_rsn_ie() -> [u8; 22] {
    [
        RSN_ELEMENT_ID, 20, // element ID, length
        0x01, 0x00, // version 1
        0x00, 0x0f, 0xac, 4, // group cipher: CCMP-128
        0x01, 0x00, // one pairwise cipher
        0x00, 0x0f, 0xac, 4, // CCMP-128
        0x01, 0x00, // one AKM suite
        0x00, 0x0f, 0xac, 2, // PSK
        0x00, 0x00, // RSN capabilities
    ]
}

/// Tells from an access point's RSN element (from its beacon or probe
/// response, exactly one element with its 2-byte header and nothing after it)
/// whether the network can be joined with WPA2-PSK and CCMP-128 as pairwise
/// cipher, and if so returns its group cipher.
///
/// Errors:
/// - [`Error::MalformedRsnElement`]: not a well-formed RSN element.
/// - [`Error::UnsupportedNetwork`]: well-formed, but it does not offer AKM
///   PSK (00-0F-AC:2) together with pairwise CCMP-128. That covers TKIP-only
///   networks, WPA2-Enterprise, WPA3-only (SAE) networks, networks that
///   require management frame protection (which this crate does not
///   negotiate), and an unknown RSN version.
///
/// A returned group cipher other than [`GroupCipher::Ccmp`] also means "not
/// supported" for this crate; it is reported instead of rejected so the
/// caller can tell the user why.
///
/// A network that has no RSN element at all is open, WEP or WPA1 and is not
/// this function's business.
pub fn ap_group_cipher(rsn_ie: &[u8]) -> Result<GroupCipher, Error> {
    let mut element = Reader::new(rsn_ie, Error::MalformedRsnElement);
    if element.u8()? != RSN_ELEMENT_ID {
        return Err(Error::MalformedRsnElement);
    }
    let length = usize::from(element.u8()?);
    let mut body = Reader::new(element.take(length)?, Error::MalformedRsnElement);
    if !element.is_empty() {
        return Err(Error::MalformedRsnElement);
    }

    if body.u16_le()? != 1 {
        return Err(Error::UnsupportedNetwork);
    }
    // Every field after the version is optional; the element may stop at any
    // field boundary and the standard's defaults then apply: CCMP for both
    // ciphers and IEEE 802.1X (not PSK) for key management.
    let mut group = SUITE_CCMP;
    let mut pairwise_ccmp = true;
    let mut akm_psk = false;
    let mut capabilities = 0;
    'fields: {
        if body.is_empty() {
            break 'fields;
        }
        group = body.array()?;
        if body.is_empty() {
            break 'fields;
        }
        pairwise_ccmp = suite_list_contains(&mut body, SUITE_CCMP)?;
        if body.is_empty() {
            break 'fields;
        }
        akm_psk = suite_list_contains(&mut body, AKM_PSK)?;
        if body.is_empty() {
            break 'fields;
        }
        capabilities = body.u16_le()?;
        // A PMKID list and a group management cipher may follow; neither
        // matters here.
    }

    if !pairwise_ccmp || !akm_psk || capabilities & CAPABILITY_MFP_REQUIRED != 0 {
        return Err(Error::UnsupportedNetwork);
    }
    Ok(match group {
        SUITE_CCMP => GroupCipher::Ccmp,
        SUITE_TKIP => GroupCipher::Tkip,
        other => GroupCipher::Other(other),
    })
}

/// Reads a suite count and that many 4-octet suite selectors.
fn suite_list_contains(body: &mut Reader<'_>, wanted: [u8; 4]) -> Result<bool, Error> {
    let count = body.u16_le()?;
    if count == 0 {
        return Err(Error::MalformedRsnElement);
    }
    let mut found = false;
    for _ in 0..count {
        found |= body.array::<4>()? == wanted;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    #[test]
    fn built_element_has_the_expected_bytes() {
        assert_eq!(
            build_rsn_ie().to_vec(),
            hex("30 14 0100 000fac04 0100 000fac04 0100 000fac02 0000")
        );
    }

    #[test]
    fn built_element_is_accepted_as_an_ap_element() {
        assert_eq!(ap_group_cipher(&build_rsn_ie()), Ok(GroupCipher::Ccmp));
    }

    #[test]
    fn wpa2_psk_ccmp_with_other_capabilities_and_trailing_fields() {
        // Capabilities 0x000c (16 replay counters), then an empty PMKID list.
        let ie = hex("30 16 0100 000fac04 0100 000fac04 0100 000fac02 0c00 0000");
        assert_eq!(ap_group_cipher(&ie), Ok(GroupCipher::Ccmp));
    }

    #[test]
    fn mixed_mode_reports_tkip_group_cipher() {
        // Pairwise CCMP and TKIP, group TKIP.
        let ie = hex("30 18 0100 000fac02 0200 000fac04 000fac02 0100 000fac02 0000");
        assert_eq!(ap_group_cipher(&ie), Ok(GroupCipher::Tkip));
    }

    #[test]
    fn other_group_cipher_is_reported_verbatim() {
        // Group GCMP-256 (00-0F-AC:9).
        let ie = hex("30 14 0100 000fac09 0100 000fac04 0100 000fac02 0000");
        assert_eq!(ap_group_cipher(&ie), Ok(GroupCipher::Other([0x00, 0x0f, 0xac, 9])));
    }

    #[test]
    fn wpa2_wpa3_transition_mode_is_accepted() {
        // AKMs PSK and SAE, management frame protection capable, not required.
        let ie = hex("30 18 0100 000fac04 0100 000fac04 0200 000fac02 000fac08 8000");
        assert_eq!(ap_group_cipher(&ie), Ok(GroupCipher::Ccmp));
    }

    #[test]
    fn tkip_only_is_unsupported() {
        let ie = hex("30 14 0100 000fac02 0100 000fac02 0100 000fac02 0000");
        assert_eq!(ap_group_cipher(&ie), Err(Error::UnsupportedNetwork));
    }

    #[test]
    fn sae_only_is_unsupported() {
        let ie = hex("30 14 0100 000fac04 0100 000fac04 0100 000fac08 c000");
        assert_eq!(ap_group_cipher(&ie), Err(Error::UnsupportedNetwork));
    }

    #[test]
    fn enterprise_is_unsupported() {
        let ie = hex("30 14 0100 000fac04 0100 000fac04 0100 000fac01 0000");
        assert_eq!(ap_group_cipher(&ie), Err(Error::UnsupportedNetwork));
    }

    #[test]
    fn psk_with_required_management_frame_protection_is_unsupported() {
        let ie = hex("30 14 0100 000fac04 0100 000fac04 0100 000fac02 c000");
        assert_eq!(ap_group_cipher(&ie), Err(Error::UnsupportedNetwork));
    }

    #[test]
    fn unknown_version_is_unsupported() {
        let ie = hex("30 14 0200 000fac04 0100 000fac04 0100 000fac02 0000");
        assert_eq!(ap_group_cipher(&ie), Err(Error::UnsupportedNetwork));
    }

    #[test]
    fn element_cut_at_a_field_boundary_uses_the_defaults() {
        // Version only, then up to the group cipher, then up to the pairwise
        // list: the AKM defaults to IEEE 802.1X, so no PSK.
        for ie in ["30 02 0100", "30 06 0100 000fac04", "30 0c 0100 000fac04 0100 000fac04"] {
            assert_eq!(ap_group_cipher(&hex(ie)), Err(Error::UnsupportedNetwork), "{ie}");
        }
        // Up to the AKM list: capabilities default to 0.
        let ie = hex("30 12 0100 000fac04 0100 000fac04 0100 000fac02");
        assert_eq!(ap_group_cipher(&ie), Ok(GroupCipher::Ccmp));
    }

    #[test]
    fn malformed_elements_are_rejected() {
        for ie in [
            "",
            "30",
            "30 00",
            "30 01 01",
            // Not an RSN element (vendor specific, WPA1).
            "dd 14 0100 000fac04 0100 000fac04 0100 000fac02 0000",
            // Length octet larger than the data.
            "30 15 0100 000fac04 0100 000fac04 0100 000fac02 0000",
            // Data after the element.
            "30 14 0100 000fac04 0100 000fac04 0100 000fac02 0000 00",
            // Zero pairwise suites.
            "30 10 0100 000fac04 0000 0100 000fac02 0000",
            // Pairwise count larger than the list.
            "30 14 0100 000fac04 0900 000fac04 0100 000fac02 0000",
            // Cut in the middle of a field.
            "30 05 0100 000fac",
            "30 07 0100 000fac04 01",
            "30 13 0100 000fac04 0100 000fac04 0100 000fac02 00",
        ] {
            assert_eq!(ap_group_cipher(&hex(ie)), Err(Error::MalformedRsnElement), "{ie}");
        }
    }

    #[test]
    fn no_prefix_or_length_mutation_panics() {
        let valid = hex("30 18 0100 000fac04 0100 000fac04 0200 000fac02 000fac08 8000");
        for len in 0..valid.len() {
            assert!(ap_group_cipher(&valid[..len]).is_err(), "prefix {len}");
            // The same prefix with a length octet that matches it.
            let mut fixed = valid[..len].to_vec();
            if let Some(length) = fixed.get_mut(1) {
                *length = (len - 2) as u8;
            }
            let _ = ap_group_cipher(&fixed);
        }
        for position in 0..valid.len() {
            for value in 0..=255u8 {
                let mut mutated = valid.clone();
                mutated[position] = value;
                let _ = ap_group_cipher(&mutated);
            }
        }
    }
}
