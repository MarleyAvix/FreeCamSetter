//! Accès aux webcams via DirectShow (fonctionne avec toute caméra UVC).

use crate::catalog::{self, Kind, Source, Tab};
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::DirectShow::{
    IAMCameraControl, IAMVideoProcAmp, IBaseFilter, ICreateDevEnum,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IEnumMoniker, IMoniker,
};
use windows::Win32::System::Ole::{ISpecifyPropertyPages, OleCreatePropertyFrame};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VariantClear};
use windows::core::{BSTR, GUID, HSTRING, IUnknown, Interface, PCWSTR};

const CLSID_SYSTEM_DEVICE_ENUM: GUID = GUID::from_u128(0x62be5d10_60eb_11d0_bd3b_00a0c911ce86);
const CLSID_VIDEO_INPUT_DEVICE_CATEGORY: GUID =
    GUID::from_u128(0x860bb310_5d01_11d0_bd3b_00a0c911ce86);

pub const FLAG_AUTO: i32 = 1;
pub const FLAG_MANUAL: i32 = 2;

/// Caméra trouvée sur le système.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub name: String,
    /// Chemin unique et stable du périphérique (sert de clé pour les profils).
    pub path: String,
    moniker: IMoniker,
}

/// Un réglage découvert sur la caméra.
#[derive(Clone, Debug)]
pub struct Control {
    pub source: Source,
    pub id: i32,
    pub label: String,
    pub tab: Tab,
    pub section: &'static str,
    pub order: usize,
    pub kind: Kind,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
    pub can_auto: bool,
    pub can_manual: bool,
    pub value: i32,
    pub auto: bool,
}

impl DeviceInfo {
    /// Identifiant court affiché sous le nom : « USB 041E:40A3 » ou « virtuelle ».
    pub fn short_id(&self) -> String {
        let p = self.path.to_lowercase();
        let grab = |tag: &str| {
            p.find(tag)
                .map(|i| p[i + tag.len()..].chars().take(4).collect::<String>())
        };
        match (grab("vid_"), grab("pid_")) {
            (Some(v), Some(pi)) => format!("USB {}:{}", v.to_uppercase(), pi.to_uppercase()),
            _ => "virtuelle".into(),
        }
    }
}

impl Control {
    pub fn key(&self) -> String {
        format!("{}:{}", self.source.key(), self.id)
    }
}

/// Liste les caméras vidéo (y compris les caméras virtuelles).
pub fn list_devices() -> windows::core::Result<Vec<DeviceInfo>> {
    let mut out = Vec::new();
    unsafe {
        let devenum: ICreateDevEnum =
            CoCreateInstance(&CLSID_SYSTEM_DEVICE_ENUM, None, CLSCTX_INPROC_SERVER)?;
        let mut en: Option<IEnumMoniker> = None;
        devenum.CreateClassEnumerator(&CLSID_VIDEO_INPUT_DEVICE_CATEGORY, &mut en, 0)?;
        // S_FALSE : aucune caméra -> en == None
        let Some(en) = en else { return Ok(out) };
        loop {
            let mut item: [Option<IMoniker>; 1] = [None];
            let mut fetched = 0u32;
            let hr = en.Next(&mut item, Some(&mut fetched));
            if hr.is_err() || fetched == 0 {
                break;
            }
            let Some(moniker) = item[0].take() else { break };
            let bag: windows::core::Result<IPropertyBag> = moniker.BindToStorage(None, None);
            let (name, path) = match bag {
                Ok(bag) => (
                    read_bag_string(&bag, "FriendlyName").unwrap_or_else(|| "Caméra".into()),
                    read_bag_string(&bag, "DevicePath"),
                ),
                Err(_) => ("Caméra".into(), None),
            };
            // Les caméras logicielles n'ont pas de DevicePath : on se rabat sur le nom.
            let path = path.unwrap_or_else(|| format!("name:{name}"));
            out.push(DeviceInfo {
                name,
                path,
                moniker,
            });
        }
    }
    Ok(out)
}

unsafe fn read_bag_string(bag: &IPropertyBag, prop: &str) -> Option<String> {
    let mut var = VARIANT::default();
    let name = HSTRING::from(prop);
    unsafe {
        bag.Read(PCWSTR(name.as_ptr()), &mut var, None).ok()?;
        let res = if var.Anonymous.Anonymous.vt == VT_BSTR {
            let b: &BSTR = &var.Anonymous.Anonymous.Anonymous.bstrVal;
            Some(b.to_string())
        } else {
            None
        };
        let _ = VariantClear(&mut var);
        res
    }
}

/// Caméra ouverte : garde le filtre DirectShow et ses interfaces de réglage.
pub struct Camera {
    pub info: DeviceInfo,
    filter: IBaseFilter,
    procamp: Option<IAMVideoProcAmp>,
    camctrl: Option<IAMCameraControl>,
}

impl Camera {
    pub fn open(info: &DeviceInfo) -> windows::core::Result<Self> {
        unsafe {
            let filter: IBaseFilter = info.moniker.BindToObject(None, None)?;
            let procamp = filter.cast::<IAMVideoProcAmp>().ok();
            let camctrl = filter.cast::<IAMCameraControl>().ok();
            Ok(Self {
                info: info.clone(),
                filter,
                procamp,
                camctrl,
            })
        }
    }

    /// Découvre automatiquement tous les réglages supportés par la caméra,
    /// connus ou non du catalogue.
    pub fn discover(&self) -> Vec<Control> {
        let mut out = Vec::new();
        for source in [Source::VideoProcAmp, Source::CameraControl] {
            for id in 0..=catalog::PROBE_MAX_ID {
                if catalog::is_excluded(source, id) {
                    continue;
                }
                let Some((min, max, step, default, caps)) = self.range(source, id) else {
                    continue;
                };
                if max < min {
                    continue;
                }
                let (label, tab, section, order, mut kind) = match catalog::lookup(source, id) {
                    Some((i, k)) => (k.label.to_string(), k.tab, k.section, i, k.kind),
                    None => (
                        format!("Réglage n°{id} ({})", source.key()),
                        Tab::Avance,
                        catalog::EXTRA_SECTION,
                        10_000 + id as usize,
                        Kind::Slider,
                    ),
                };
                // Un curseur 0..1 s'affiche mieux en case à cocher.
                if matches!(kind, Kind::Slider) && min == 0 && max == 1 {
                    kind = Kind::Toggle;
                }
                let (value, flags) = self.get(source, id).unwrap_or((default, FLAG_MANUAL));
                out.push(Control {
                    source,
                    id,
                    label,
                    tab,
                    section,
                    order,
                    kind,
                    min,
                    max,
                    step: step.max(1),
                    default,
                    can_auto: caps & FLAG_AUTO != 0,
                    can_manual: caps & FLAG_MANUAL != 0 || caps == 0,
                    value,
                    auto: flags & FLAG_AUTO != 0,
                });
            }
        }
        out.sort_by_key(|c| (c.tab, c.order, c.source));
        out
    }

    fn range(&self, source: Source, id: i32) -> Option<(i32, i32, i32, i32, i32)> {
        let (mut min, mut max, mut step, mut def, mut caps) = (0, 0, 0, 0, 0);
        let ok = unsafe {
            match source {
                Source::VideoProcAmp => self
                    .procamp
                    .as_ref()?
                    .GetRange(id, &mut min, &mut max, &mut step, &mut def, &mut caps)
                    .is_ok(),
                Source::CameraControl => self
                    .camctrl
                    .as_ref()?
                    .GetRange(id, &mut min, &mut max, &mut step, &mut def, &mut caps)
                    .is_ok(),
            }
        };
        ok.then_some((min, max, step, def, caps))
    }

    pub fn get(&self, source: Source, id: i32) -> Option<(i32, i32)> {
        let (mut v, mut f) = (0, 0);
        let ok = unsafe {
            match source {
                Source::VideoProcAmp => self.procamp.as_ref()?.Get(id, &mut v, &mut f).is_ok(),
                Source::CameraControl => self.camctrl.as_ref()?.Get(id, &mut v, &mut f).is_ok(),
            }
        };
        ok.then_some((v, f))
    }

    pub fn set(
        &self,
        source: Source,
        id: i32,
        value: i32,
        auto: bool,
    ) -> windows::core::Result<()> {
        let flags = if auto { FLAG_AUTO } else { FLAG_MANUAL };
        unsafe {
            match source {
                Source::VideoProcAmp => match &self.procamp {
                    Some(p) => p.Set(id, value, flags),
                    None => Err(windows::core::Error::empty()),
                },
                Source::CameraControl => match &self.camctrl {
                    Some(c) => c.Set(id, value, flags),
                    None => Err(windows::core::Error::empty()),
                },
            }
        }
    }

    /// Ouvre les pages de réglages fournies par le pilote du fabricant :
    /// elles contiennent parfois des options propres à la marque.
    pub fn open_driver_pages(&self, owner: HWND) -> windows::core::Result<()> {
        unsafe {
            let pages: ISpecifyPropertyPages = self.filter.cast()?;
            let cauuid = pages.GetPages()?;
            let unk: IUnknown = self.filter.cast()?;
            let objs = [Some(unk)];
            let caption = HSTRING::from(self.info.name.as_str());
            let res = OleCreatePropertyFrame(
                owner,
                0,
                0,
                PCWSTR(caption.as_ptr()),
                1,
                objs.as_ptr(),
                cauuid.cElems,
                cauuid.pElems as *const GUID,
                0,
                None,
                None,
            );
            if !cauuid.pElems.is_null() {
                CoTaskMemFree(Some(cauuid.pElems as *const c_void));
            }
            res
        }
    }
}

/// Applique des réglages enregistrés. Renvoie le nombre d'échecs.
pub fn apply_settings(
    cam: &Camera,
    controls: &[Control],
    settings: &crate::profiles::Settings,
) -> usize {
    let mut errors = 0;
    // D'abord les modes auto/manuel, puis les valeurs : une exposition
    // manuelle n'est acceptée qu'une fois l'auto désactivé.
    for pass in 0..2 {
        for c in controls {
            let Some(s) = settings.get(&c.key()) else {
                continue;
            };
            if pass == 0 && !c.can_auto {
                continue;
            }
            let value = s.value.clamp(c.min, c.max);
            let auto = s.auto && c.can_auto;
            if cam.set(c.source, c.id, value, auto).is_err() && pass == 1 {
                errors += 1;
            }
        }
    }
    errors
}
