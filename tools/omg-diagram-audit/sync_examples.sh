#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
TARGET_DIR="${SYSSUR_OMG_EXAMPLES_DIR:-${REPO_ROOT}/examples/omg-sysml-v2-examples}"
REMOTE_URL="https://github.com/Systems-Modeling/SysML-v2-Release.git"
BRANCH="${SYSSUR_OMG_BRANCH:-master}"

if [[ -d "${TARGET_DIR}/.git" ]]; then
    echo "Updating existing SysML-v2-Release checkout in ${TARGET_DIR} (branch: ${BRANCH})..."
    git -C "${TARGET_DIR}" sparse-checkout set sysml/src/examples
    git -C "${TARGET_DIR}" fetch --depth 1 origin "${BRANCH}"
    git -C "${TARGET_DIR}" checkout -B "${BRANCH}" FETCH_HEAD
else
    echo "Cloning SysML-v2-Release (sparse: sysml/src/examples, branch: ${BRANCH}) into ${TARGET_DIR}..."
    mkdir -p "$(dirname "${TARGET_DIR}")"
    git clone \
        --depth 1 \
        --filter=blob:none \
        --sparse \
        --branch "${BRANCH}" \
        "${REMOTE_URL}" \
        "${TARGET_DIR}"
    git -C "${TARGET_DIR}" sparse-checkout set sysml/src/examples
fi

HEAD_SHA="$(git -C "${TARGET_DIR}" rev-parse HEAD)"
echo "SysML-v2-Release ready at ${TARGET_DIR} (HEAD: ${HEAD_SHA})"
