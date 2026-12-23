//! The networks Nexora can publish on, and how to get the access each one asks for.

use super::oauth::REDIRECT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Network {
    YouTube,
    TikTok,
    Instagram,
    X,
}

pub struct Info {
    pub network: Network,
    /// Name in the secure store.
    pub id: &'static str,
    pub name: &'static str,
    /// What happens to a video published there.
    pub note: &'static str,
    pub id_label: &'static str,
    /// Empty = the network does not need it.
    pub secret_label: &'static str,
    /// The access is pasted instead of granted in the browser. Empty = in the browser.
    pub token_label: &'static str,
    pub steps: &'static [&'static str],
    /// Where the app's id is created.
    pub console_url: &'static str,
    /// Where a video is uploaded by hand.
    pub upload_url: &'static str,
}

pub const NETWORKS: [Info; 4] = [
    Info {
        network: Network::YouTube,
        id: "youtube",
        name: "YouTube",
        note: "Se publica en tu canal. Los verticales de hasta 3 minutos salen como Shorts.",
        id_label: "ID de cliente",
        secret_label: "Secreto del cliente",
        token_label: "",
        steps: &[
            "En Google Cloud, crea un proyecto y activa «YouTube Data API v3».",
            "Configura la pantalla de consentimiento y agrega tu correo como usuario de prueba.",
            "En Credenciales, crea un ID de cliente de OAuth de tipo «App de escritorio».",
            "Copia aquí el ID y el secreto, y pulsa «Vincular».",
            "Hasta que Google verifique tu proyecto, los videos quedan en privado; y en modo de prueba hay que vincular otra vez cada 7 días.",
        ],
        console_url: "https://console.cloud.google.com/apis/credentials",
        upload_url: "https://studio.youtube.com",
    },
    Info {
        network: Network::TikTok,
        id: "tiktok",
        name: "TikTok",
        note: "Llega como borrador a tu buzón de TikTok; el texto se pega y se publica desde el celular.",
        id_label: "Client key",
        secret_label: "Client secret",
        token_label: "",
        steps: &[
            "En TikTok for Developers, crea una app de escritorio.",
            "Agrega «Login Kit» y «Content Posting API», con los permisos user.info.basic y video.upload.",
            "Registra la dirección de retorno que aparece abajo.",
            "Copia aquí el client key y el client secret, y pulsa «Vincular».",
            "TikTok tiene que aprobar la app; mientras tanto usa su modo Sandbox con tu cuenta.",
        ],
        console_url: "https://developers.tiktok.com/apps",
        upload_url: "https://www.tiktok.com/tiktokstudio/upload",
    },
    Info {
        network: Network::Instagram,
        id: "instagram",
        name: "Instagram",
        note: "Se publica como Reel, a la vista de todos (de 3 s a 15 min y hasta 300 MB).",
        id_label: "ID de la app de Meta",
        secret_label: "Clave secreta de la app",
        token_label: "Token de acceso",
        steps: &[
            "Tu Instagram debe ser profesional (creador o empresa) y estar conectado a una página de Facebook.",
            "En Meta for Developers, crea una app de tipo «Empresa» y copia su ID y su clave secreta.",
            "Abre el Explorador de la API Graph, elige tu app y pide los permisos instagram_basic, instagram_content_publish, pages_show_list y pages_read_engagement.",
            "Genera el token, elige tu página y tu Instagram, pega el token aquí y pulsa «Vincular». Nexora lo cambia por uno de larga duración.",
        ],
        console_url: "https://developers.facebook.com/tools/explorer/",
        upload_url: "https://www.instagram.com/",
    },
    Info {
        network: Network::X,
        id: "x",
        name: "X",
        note: "Se publica a la vista de todos. X cobra por usar su API: unos 0,015 USD por publicación.",
        id_label: "Client ID",
        secret_label: "",
        token_label: "",
        steps: &[
            "En la consola de desarrolladores de X, crea una app y carga saldo.",
            "En la configuración de acceso de usuarios elige «Native App» con permiso de lectura y escritura.",
            "Registra la dirección de retorno que aparece abajo, exactamente igual.",
            "Copia aquí el Client ID (OAuth 2.0) y pulsa «Vincular».",
        ],
        console_url: "https://console.x.com",
        upload_url: "https://x.com/compose/post",
    },
];

pub fn info(network: Network) -> &'static Info {
    NETWORKS
        .iter()
        .find(|i| i.network == network)
        .unwrap_or(&NETWORKS[0])
}

impl Info {
    /// The address to register in the network's console, if it needs one.
    pub fn redirect(&self) -> &'static str {
        match self.network {
            Network::TikTok | Network::X => REDIRECT,
            // Google accepts any local address for desktop apps; Instagram uses a token.
            Network::YouTube | Network::Instagram => "",
        }
    }
}
