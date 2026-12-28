//! `MetaGraph` port over `infra_meta_graph::GraphClient` (read-only calls
//! with the user's system user token).

use async_trait::async_trait;
use infra_meta_graph::{Error, GraphClient, SCOPE_MANAGEMENT, SCOPE_MESSAGING};

use crate::domain::entities::connection::{
    AppSecret, DiscoveredWaba, PhoneNumber, SystemUserToken, Template, TokenScope,
};
use crate::domain::entities::tech_provider::{ProductApp, SignupCode};
use crate::domain::repositories::{GraphError, MetaGraph};
use infra_meta_graph::MessageTemplate;

pub struct GraphMetaApi {
    graph: GraphClient,
}

impl GraphMetaApi {
    pub fn new(graph: GraphClient) -> Self {
        Self { graph }
    }
}

fn template(t: MessageTemplate) -> Template {
    Template {
        template_id: t.id,
        name: t.name,
        language: t.language,
        status: t.status,
        category: t.category,
        correct_category: t.correct_category,
        previous_category: t.previous_category,
        components: t.components.map(|c| c.to_string()),
    }
}

fn phone(p: infra_meta_graph::PhoneNumber) -> PhoneNumber {
    PhoneNumber {
        phone_number_id: p.id,
        display_phone_number: p.display_phone_number,
        verified_name: p.verified_name,
        quality_rating: p.quality_rating,
        quality_checked_at: None,
        quality_changed_at: None,
    }
}

fn graph_error(e: Error) -> GraphError {
    match e {
        Error::InvalidToken => GraphError::InvalidToken,
        Error::InvalidCode => GraphError::InvalidCode,
        Error::NotFound | Error::PermissionDenied { .. } => GraphError::NoAccess,
        Error::RateLimited { retry_after } => GraphError::RateLimited {
            retry_after_secs: retry_after.map(|d| d.as_secs()),
        },
        e @ (Error::Unavailable(_) | Error::Api { .. } | Error::Decode(_)) => {
            GraphError::Unavailable(e.to_string())
        }
    }
}

#[async_trait]
impl MetaGraph for GraphMetaApi {
    async fn inspect_token(&self, token: &SystemUserToken) -> Result<TokenScope, GraphError> {
        let info = self
            .graph
            .debug_token(token.expose())
            .await
            .map_err(graph_error)?;
        if !info.is_valid {
            return Err(GraphError::InvalidToken);
        }
        Ok(TokenScope {
            waba_ids: info.waba_ids(),
            can_read: info.has_scope(SCOPE_MANAGEMENT),
            can_send: info.has_scope(SCOPE_MESSAGING),
            app_id: info.app_id,
        })
    }

    async fn discover_waba(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<DiscoveredWaba, GraphError> {
        let t = token.expose();
        let waba = self.graph.waba(t, waba_id).await.map_err(graph_error)?;
        let phones = self
            .graph
            .phone_numbers(t, waba_id)
            .await
            .map_err(graph_error)?;
        let templates = self
            .graph
            .message_templates(t, waba_id)
            .await
            .map_err(graph_error)?;
        Ok(DiscoveredWaba {
            waba_id: waba.id,
            name: waba.name,
            currency: waba.currency,
            timezone_id: waba.timezone_id,
            phone_numbers: phones.into_iter().map(phone).collect(),
            templates: templates.into_iter().map(template).collect(),
        })
    }

    async fn templates(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<Vec<Template>, GraphError> {
        let templates = self
            .graph
            .message_templates(token.expose(), waba_id)
            .await
            .map_err(graph_error)?;
        Ok(templates.into_iter().map(template).collect())
    }

    async fn phone_numbers(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<Vec<PhoneNumber>, GraphError> {
        let phones = self
            .graph
            .phone_numbers(token.expose(), waba_id)
            .await
            .map_err(graph_error)?;
        Ok(phones.into_iter().map(phone).collect())
    }

    async fn check_waba(&self, token: &SystemUserToken, waba_id: &str) -> Result<(), GraphError> {
        self.graph
            .waba(token.expose(), waba_id)
            .await
            .map(|_| ())
            .map_err(graph_error)
    }

    async fn check_app_secret(&self, app_id: &str, secret: &AppSecret) -> Result<(), GraphError> {
        self.graph
            .check_app_secret(app_id, secret.expose())
            .await
            .map_err(graph_error)
    }

    async fn subscribe_app(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<(), GraphError> {
        self.graph
            .subscribe_app(token.expose(), waba_id)
            .await
            .map_err(graph_error)
    }

    async fn exchange_code(
        &self,
        app: &ProductApp,
        code: &SignupCode,
    ) -> Result<SystemUserToken, GraphError> {
        let token = self
            .graph
            .exchange_code(&app.app_id, &app.app_secret, code.expose())
            .await
            .map_err(graph_error)?;
        SystemUserToken::parse(&token)
            .ok_or_else(|| GraphError::Unavailable("unexpected access token from Meta".into()))
    }
}
