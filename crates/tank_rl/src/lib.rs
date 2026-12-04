//! 高吞吐无锁多线程 RL 批量模拟环境 (`VecEnv`)、结构化特征编码与纯 Rust 神经策略训练/推理引擎。

#![forbid(unsafe_code)]

pub mod obs;
pub mod policy;
pub mod schema;
pub mod trainer;
pub mod vec_env;

pub use obs::encode_features;
pub use policy::MlpPolicy;
pub use schema::{
    decode_discrete_action, PolicyWeights, RewardConfig, VecEnvConfig, VecStepBatch,
    RL_ACTION_COUNT, RL_FEAT_DIM,
};
pub use trainer::{TrainConfig, TrainReport, train_es_self_play};
pub use vec_env::{OpponentMode, VecEnv};
