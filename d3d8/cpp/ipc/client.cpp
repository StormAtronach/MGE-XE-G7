#include "client.h"
#include "mge/dlformat.h"
#include "support/log.h"

#include <algorithm>
#include <cassert>
#include <cstdio>
#include <cstring>

extern bool g_isProcessExiting;

// ideally this would go in beginRpc, but we can't put it there because we
// need to check that the previous command has finished before we start
// manipulating parameters
#define WAIT_FOR_PREVIOUS_COMMAND { \
	if (tryWaitForCompletion() != WakeReason::Complete) { \
		return false; \
	} \
}

namespace {
}

namespace IPC {
	Client::Client() :
		m_process(INVALID_HANDLE_VALUE),
		m_sharedMem(INVALID_HANDLE_VALUE),
		m_rpcStartEvent(INVALID_HANDLE_VALUE),
		m_rpcCompleteEvent(INVALID_HANDLE_VALUE),
		m_job(INVALID_HANDLE_VALUE),
		m_ipcParameters(nullptr),
		m_isRpcPending(false),
		m_launchState(Inactive)
	{}

	Client::~Client() {
		if (!g_isProcessExiting) {
			stopServer();
		}
	}

	void Client::stopServer() {
		m_isRpcPending = false;

		if (m_process != INVALID_HANDLE_VALUE && m_process != NULL) {
			auto waitResult = WaitForSingleObject(m_process, 0);
			if (waitResult == WAIT_TIMEOUT) {
				TerminateProcess(m_process, 0);
			}
		}

		CleanupHandle(m_job);
		CleanupHandle(m_process);
		CleanupHandle(m_rpcCompleteEvent);
		CleanupHandle(m_rpcStartEvent);
		if (m_ipcParameters != nullptr) {
			UnmapViewOfFile(m_ipcParameters);
			m_ipcParameters = nullptr;
		}
		CleanupHandle(m_sharedMem);
		m_launchState = Inactive;
	}
}
