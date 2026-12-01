use std::sync::Arc;

use asset::AssetProvider;
use savings::SavingsProvider;
use shared::AssetId;

use crate::{NOT_FOUND, UseCaseError};

pub struct DeleteSavings {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub savings_provider: Arc<dyn SavingsProvider>,
}

pub struct Command {
    pub asset_id: AssetId,
}

pub struct Output {
    pub name: String,
}

impl DeleteSavings {
    /// Retire les conditions d'un livret : il se valorise de nouveau à la main, sans estimation. Les valorisations
    /// saisies restent.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let asset = self
            .asset_provider
            .read(&command.asset_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        self.savings_provider.delete(&asset.id).await?;
        Ok(Output { name: asset.name })
    }
}
