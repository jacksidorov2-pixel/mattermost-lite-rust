//! Native Mattermost color themes. Upstream design reference:
//! mattermost/mattermost/webapp/channels/src/packages/mattermost-redux/src/constants/preferences.ts
//! (webapp is Apache-2.0). No React, CSS, fonts or artwork copied.
use eframe::egui::Color32;
use crate::model::Preference;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub top: Color32, pub nav: Color32, pub rail: Color32,
    pub surface: Color32, pub editor: Color32, pub selected: Color32,
    pub active: Color32, pub border: Color32, pub muted: Color32,
    pub text: Color32, pub sidebar_text: Color32, pub sidebar_muted: Color32,
    pub link: Color32, pub separator: Color32, pub dark: bool,
}
fn hex(value: &str) -> Option<Color32> {
    if value.len() != 7 || !value.starts_with('#')
        || !value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit) { return None; }
    let r = u8::from_str_radix(&value[1..3],16).ok()?;
    let g = u8::from_str_radix(&value[3..5],16).ok()?;
    let b = u8::from_str_radix(&value[5..7],16).ok()?;
    Some(Color32::from_rgb(r,g,b))
}
fn rgb(value: &str) -> Color32 { hex(value).expect("static theme hex") }
fn mix(a: Color32, b: Color32, weight: u16) -> Color32 {
    let blend = |x: u8,y: u8| ((u16::from(x)*(100-weight)+u16::from(y)*weight)/100) as u8;
    Color32::from_rgb(blend(a.r(),b.r()),blend(a.g(),b.g()),blend(a.b(),b.b()))
}
fn dark(bg: Color32) -> bool {
    2126*u32::from(bg.r())+7152*u32::from(bg.g())+722*u32::from(bg.b()) < 1280000
}
impl Palette {
    pub fn classic(is_dark: bool) -> Self {
        let (top,nav,rail,surface,editor,selected,border,muted,text) = if is_dark {
            ("#293e49","#1f3541","#1a2f39","#1c333f","#223945","#ae4f27",
                "#3b525e","#90a6af","#dfe8eb")
        } else {
            ("#edf3f7","#f6f9fc","#e4edf3","#ffffff","#f9fcfe","#cbe3f6",
                "#d1dbe2","#627580","#213441")
        };
        let text = rgb(text); let muted = rgb(muted);
        Self {top:rgb(top),nav:rgb(nav),rail:rgb(rail),surface:rgb(surface),
            editor:rgb(editor),selected:rgb(selected),
            active:if is_dark {rgb("#ae4f27")} else {rgb("#cbe3f6")},
            border:rgb(border),muted,text,sidebar_text:text,sidebar_muted:muted,
            link:if is_dark {rgb("#7eb6e6")} else {rgb("#1c58d9")},
            separator:rgb("#ff8800"),dark:is_dark}
    }
    pub fn preset(name: &str) -> Option<Self> {
        let (top,nav,rail,hover,center,text,sidebar,button,link,sep) =
            match name.to_ascii_lowercase().as_str() {
                "denim"=>("#192a4d","#1e325c","#162545","#28427b","#ffffff",
                    "#3f4350","#ffffff","#1c58d9","#1c58d9","#cc8f00"),
                "sapphire"=>("#123b91","#1543a3","#123582","#2a58ba","#ffffff",
                    "#3f4350","#ffffff","#1c58d9","#1c58d9","#15b7b7"),
                "quartz"=>("#ebecef","#f4f4f6","#e5e7eb","#e8eaed","#ffffff",
                    "#3f4350","#1f2228","#1c58d9","#1c58d9","#15b7b7"),
                "indigo"=>("#182339","#151e32","#1c2740","#222c3f","#111827",
                    "#dddfe4","#ffffff","#4a7ce8","#5d89ea","#81a3ef"),
                "onyx"=>("#24272d","#202228","#292c33","#25262a","#191b1f",
                    "#e3e4e8","#ffffff","#4a7ce8","#5d89ea","#1adbdb"),
                _=>return None,
            };
        let surface=rgb(center);let text=rgb(text);let nav=rgb(nav);
        let sidebar_text=rgb(sidebar);
        Some(Self {top:rgb(top),nav,rail:rgb(rail),surface,editor:surface,
            selected:rgb(hover),active:rgb(button),border:mix(surface,text,16),
            muted:mix(surface,text,65),text,sidebar_text,
            sidebar_muted:mix(nav,sidebar_text,70),
            link:rgb(link),separator:rgb(sep),dark:dark(surface)})
    }
    pub fn from_server(value: &str) -> Option<Self> {
        if value.len()>4096{return None;}
        let v:serde_json::Value=serde_json::from_str(value).ok()?;
        if let Some(s)=v.as_str(){return Self::preset(s);}
        let obj=v.as_object()?;
        let kind=obj.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
        if Self::preset(kind).is_none() && !obj.contains_key("sidebarBg")
            && !obj.contains_key("centerChannelBg"){return None;}
        let mut p=Self::preset(kind).unwrap_or_else(||Self::preset("denim").unwrap());
        let get=|name:&str,fallback:Color32|obj.get(name)
            .and_then(serde_json::Value::as_str).and_then(hex).unwrap_or(fallback);
        p.top=get("sidebarHeaderBg",p.top);
        p.nav=get("sidebarBg",p.nav);
        p.rail=get("sidebarTeamBarBg",p.rail);
        p.surface=get("centerChannelBg",p.surface);
        p.editor=p.surface;
        p.text=get("centerChannelColor",p.text);
        p.sidebar_text=get("sidebarText",p.sidebar_text);
        p.selected=get("sidebarTextHoverBg",p.selected);
        p.active=get("buttonBg",p.active);
        p.link=get("linkColor",p.link);
        p.separator=get("newMessageSeparator",p.separator);
        p.dark=dark(p.surface);
        p.border=mix(p.surface,p.text,16);
        p.muted=mix(p.surface,p.text,65);
        p.sidebar_muted=mix(p.nav,p.sidebar_text,70);
        Some(p)
    }
    pub fn role(self,token:Color32)->Color32{
        if token==Color32::from_rgb(41,62,73){self.top}
        else if token==Color32::from_rgb(26,45,57){self.surface}
        else if token==Color32::from_rgb(31,53,65){self.nav}
        else if token==Color32::from_rgb(26,47,57){self.rail}
        else if token==Color32::from_rgb(174,79,39){self.active}
        else if token==Color32::from_rgb(28,51,63){self.surface}
        else if token==Color32::from_rgb(59,82,94){self.border}
        else if token==Color32::from_rgb(144,166,175){self.muted}
        else if token==Color32::from_rgb(223,232,235){self.text}
        else{token}
    }
}
pub fn choose(mode:&str,prefs:&[Preference],team:&str,is_dark:bool)->Palette{
    if mode=="server" {
        let find=|name:&str|prefs.iter().find(|p|p.category=="theme"&&p.name==name)
            .and_then(|p|Palette::from_server(&p.value));
        let candidate=if team.is_empty(){None}else{find(team)};
        candidate.or_else(||find("")).unwrap_or_else(||Palette::classic(is_dark))
    }else if mode=="classic"{Palette::classic(is_dark)}
    else{Palette::preset(mode).unwrap_or_else(||Palette::classic(is_dark))}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn official_presets_cover_light_and_dark_and_have_distinct_text(){
        for name in ["denim","sapphire","quartz","indigo","onyx"] {
            let p=Palette::preset(name).unwrap();
            assert_ne!(p.surface,p.text);
            assert_ne!(p.nav,p.sidebar_text);
        }
        assert!(Palette::preset("indigo").unwrap().dark);
        assert!(!Palette::preset("quartz").unwrap().dark);
    }
    #[test]
    fn server_pref_team_override_and_custom_tokens(){
        let prefs=vec![
            Preference{category:"theme".into(),name:"".into(),
                value:r#"{"type":"Denim"}"#.into()},
            Preference{category:"theme".into(),name:"team".into(),
                value:r##"{"type":"Indigo","sidebarBg":"#010203"}"##.into()},
        ];
        assert_eq!(choose("server",&prefs,"team",true).nav,Color32::from_rgb(1,2,3));
        assert_eq!(choose("server",&prefs,"other",true),Palette::preset("denim").unwrap());
        assert_eq!(choose("classic",&prefs,"team",false),Palette::classic(false));
        assert!(Palette::from_server("bad").is_none());
        assert!(Palette::from_server(&"a".repeat(5000)).is_none());
    }
}
