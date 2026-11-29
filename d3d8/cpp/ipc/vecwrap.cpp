#include "ipc/vecwrap.h"

IpcClientVector::IpcClientVector() : m_view(), m_isAtBeginning(true), m_nextIndex(0) {}
IpcClientVector::IpcClientVector(const IPC::VecView<RenderMesh>& view) : m_view(view), m_isAtBeginning(true), m_nextIndex(0) {
	restart();
}

IpcClientVector& IpcClientVector::operator=(const IpcClientVector& other) {
	m_view = other.m_view;
	m_isAtBeginning = other.m_isAtBeginning;
	m_nextIndex = other.m_nextIndex;
	return *this;
}

void IpcClientVector::restart() {
	m_view.set_index(0);
	m_isAtBeginning = true;
	m_nextIndex = 0;
}

const RenderMesh& IpcClientVector::first() {
	m_isAtBeginning = true;
	m_nextIndex = 0;
	return m_view.front();
}

const RenderMesh& IpcClientVector::next() {
	// Return the current element before advancing so a window remap cannot invalidate the result.
	if (m_isAtBeginning) {
		m_isAtBeginning = false;
		m_nextIndex = 1;
		return m_view.front();
	} else {
		++m_nextIndex;
		return *++m_view;
	}
}

std::uint32_t IpcClientVector::size() const {
	return m_view.size();
}

void IpcClientVector::clear() {
	m_view.clear();
}

