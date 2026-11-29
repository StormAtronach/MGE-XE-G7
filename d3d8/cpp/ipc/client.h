#pragma once

#include "support/winheader.h"
#include "ipc/bridge.h"
#include "ipc/view.h"

#include <cassert>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace IPC {
	/**
	* @class Client
	* @brief An interface to the 64-bit server for the 32-bit client.
	* 
	* Client provides an interface to RPC to the server process. The current main purpose of the server is to host the
	* distant land QuadTrees and search them for visible meshes, providing the visible set to the client. To support
	* this, the server provides an API to allocate shared vectors in which the visible sets (or other data) can be
	* stored and shared with the client.
	* 
	* Because rendering is done on the client side, D3D resources must be allocated on the client side. However, the
	* server's distant land structures contain references to these resources. The server therefore provides APIs for
	* the client to push resource information to the server during distant land initialization. The remainder of the
	* API deals with controlling settings related to visible distant meshes and searching the QuadTrees for currently
	* visible meshes.
	* 
	* The server process must be started by the client via the startServer method. This method blocks until the server
	* signals that it has finished initializing and is ready to accept RPCs.
	* 
	* To provide opportunities for parallelism, all RPC methods are asynchronous except the ones that contain the word
	* "blocking". For asynchronous calls that return a value, there will be a corresponding `await` method that will
	* block until the result is available and return it. For asynchronous calls that don't return a value, you can use
	* the generic `waitForCompletion` method to wait for the RPC to complete. The blocking methods will return the
	* result directly.
	* 
	* Only one RPC may be active at a time. If an attempt is made to start another RPC while a previous one is still
	* active, the new RPC will block until the previous RPC is complete. This means that it's not necessary to
	* explicitly wait for RPC completion if you don't care about the results. You can fire off an asynchronous call and
	* move on, and the next RPC request will block if necessary before starting.
	*/
	class Client {
	public:
		enum LaunchState {
			Inactive,
			LaunchedPendingBootstrap,
			RuntimeActive,
		};

	private:
		HANDLE m_sharedMem;
		HANDLE m_rpcStartEvent;
		union {
			struct {
				HANDLE m_process;
				HANDLE m_rpcCompleteEvent;
			};
			HANDLE m_waitHandles[2];
		};
		HANDLE m_job;
		Parameters* m_ipcParameters;
		bool m_isRpcPending;
		LaunchState m_launchState;

		WakeReason tryWaitForCompletion(DWORD ms = MaxWait);

	public:
		Client();
		~Client();
		Client(const Client&) = delete;
		Client& operator=(const Client&) = delete;

		bool launchServer(const char* executable, const char* workingDirectory = nullptr);
		bool startServer(const char* executable, const char* workingDirectory = nullptr);
		void stopServer();

		/**
		* @brief Asynchronously do a coarse search for visible meshes.
		* @param visibleSet ID of a shared vector of RenderMesh objects which will be populated with the results of the search.
		* @param viewFrustum The camera's current view frustum.
		* @param setFlags Flags indicating which types of meshes to search for. One or more of VIS_NEAR, VIS_FAR, VIS_VERY_FAR,
		*                 VIS_STATIC (= all 3 of the preceding flags), VIS_GRASS, VIS_LAND, or VIS_WATER.
		* @param sort The desired sorting of the result set, if any. If no sorting is requested (the default), the server will
		*             enable parallel writing on the vector, allowing the client to iterate over the results as they're
		*             populated, if desired (@ref VecView::start_read).
		* @return Whether the RPC was issued successfully.
		*/
		bool getVisibleMeshesCoarse(VecId visibleSet, const ViewFrustum& viewFrustum, DWORD setFlags, VisibleSetSort sort = VisibleSetSort::None);

		/**
		* @brief Asynchronously search for visible meshes.
		* @param visibleSet ID of a shared vector of RenderMesh objects which will be populated with the results of the search.
		* @param viewFrustum The camera's current view frustum.
		* @param viewSphere A sphere defining the region within the draw distance.
		* @param setFlags Flags indicating which types of meshes to search for. One or more of VIS_NEAR, VIS_FAR, VIS_VERY_FAR,
		*                 VIS_STATIC (= all 3 of the preceding flags), VIS_GRASS, VIS_LAND, or VIS_WATER.
		* @param sort The desired sorting of the result set, if any. If no sorting is requested (the default), the server will
		*             enable parallel writing on the vector, allowing the client to iterate over the results as they're
		*             populated, if desired (@ref VecView::start_read).
		* @return Whether the RPC was issued successfully.
		*/
		bool getVisibleMeshes(
			VecId visibleSet,
			const ViewFrustum& viewFrustum,
			const D3DXVECTOR4& viewSphere,
			DWORD setFlags,
			float nearStaticEnd,
			float farStaticEnd,
			VisibleSetSort sort = VisibleSetSort::None
		);

		WakeReason waitForCompletion(DWORD ms = MaxWait);
	};
}
