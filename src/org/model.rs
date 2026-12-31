use serde::{Deserialize, Serialize};

/// A materialized path such as /id1/id2/id3/ includes leading and trailing slashes.
/// Match by prefix to select the node and its descendants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgNode {
    pub id: String,
    pub code: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub path: String,
    pub depth: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Many-to-many membership without a primary organization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgMembership {
    pub id: String,
    pub user_id: String,
    pub org_node_id: String,
    pub created_at: String,
}

/// Direct member details with current quota mode.
#[derive(Debug, Clone, Serialize)]
pub struct NodeMember {
    pub id: String,
    pub employee_id: String,
    pub name: String,
    pub email: String,
}

/// Compact membership for user and statistics APIs.
/// Replaces the retired business_unit, department and team columns.
#[derive(Debug, Clone, Serialize)]
pub struct OrgNodeBrief {
    pub id: String,
    pub code: String,
    pub name: String,
}

/// Return one row per membership with user and node details.
#[derive(Debug, Clone, Serialize)]
pub struct OrgMemberRow {
    pub id: String,
    pub employee_id: String,
    pub name: String,
    pub email: String,
    pub org_node_id: String,
    pub org_node_code: String,
    pub org_node_name: String,
}
